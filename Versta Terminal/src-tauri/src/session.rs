use crate::{profiles, profiles::Profile, shell_integration};
use eframe::egui;
use egui_xterm::{TerminalInput, TerminalIoError, TerminalSize};
use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::{
    mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError},
    Arc, Mutex,
};

pub struct Session {
    input: SyncSender<Vec<u8>>,
    output: Receiver<Vec<u8>>,
    pending: Vec<u8>,
    offset: usize,
    closed: bool,
    killer: Box<dyn ChildKiller + Send + Sync>,
    exit: Arc<Mutex<Option<u32>>>,
    master: Box<dyn MasterPty + Send>,
    _startup_files: shell_integration::StartupFiles,
}

impl Session {
    pub fn exit_code(&self) -> Option<u32> {
        *self.exit.lock().unwrap()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if self.exit_code().is_none() {
            let _ = self.killer.kill();
        }
    }
}

impl TerminalInput for Session {
    fn poll_read(&mut self, buf: &mut [u8]) -> Result<usize, TerminalIoError> {
        if self.offset == self.pending.len() {
            match self.output.try_recv() {
                Ok(chunk) => {
                    self.pending = chunk;
                    self.offset = 0;
                }
                Err(TryRecvError::Empty) => return Ok(0),
                Err(TryRecvError::Disconnected) => {
                    self.closed = true;
                    return Err(TerminalIoError::Closed);
                }
            }
        }
        let count = buf.len().min(self.pending.len() - self.offset);
        buf[..count].copy_from_slice(&self.pending[self.offset..self.offset + count]);
        self.offset += count;
        Ok(count)
    }

    fn write_bytes(&mut self, bytes: &[u8]) -> Result<(), TerminalIoError> {
        self.input
            .try_send(bytes.to_vec())
            .map_err(|error| match error {
                TrySendError::Full(_) => TerminalIoError::message("The shell input queue is busy."),
                TrySendError::Disconnected(_) => TerminalIoError::Closed,
            })
    }

    fn resize(&mut self, size: TerminalSize) -> Result<(), TerminalIoError> {
        self.master
            .resize(pty_size(size))
            .map_err(|error| TerminalIoError::message(error.to_string()))
    }

    fn is_closed(&self) -> bool {
        self.closed
    }
}

fn pty_size(size: TerminalSize) -> PtySize {
    PtySize {
        rows: size.rows.clamp(2, 1000),
        cols: size.cols.clamp(2, 1000),
        pixel_width: size.pixel_width,
        pixel_height: size.pixel_height,
    }
}

pub fn launch(
    profile: Profile,
    directory: PathBuf,
    helper: Option<PathBuf>,
    inherit: bool,
    ctx: egui::Context,
) -> Result<Session, String> {
    let mut env = profiles::variables(inherit);
    let mut command = CommandBuilder::new(&profile.executable);
    command.args(&profile.args);
    let helper = helper.filter(|_| !profile.guest);
    if let Some(helper) = &helper {
        profiles::add_helper_to_path(&mut env, helper)?;
    }
    if profile.guest {
        command.arg("--cd");
        command.arg(&directory);
    }
    command.cwd(directory);
    command.env_clear();
    for (name, value) in &env {
        command.env(name, value);
    }
    let startup_files = if let Some(helper) = &helper {
        shell_integration::configure(&mut command, &profile, &env, helper)
            .map_err(|error| error.to_string())?
    } else {
        Default::default()
    };
    command.env("TERM", "xterm-256color");
    command.env("COLORTERM", "truecolor");
    let pair = native_pty_system()
        .openpty(pty_size(TerminalSize::default()))
        .map_err(|error| error.to_string())?;
    let mut reader = pair
        .master
        .try_clone_reader()
        .map_err(|error| error.to_string())?;
    let mut writer = pair
        .master
        .take_writer()
        .map_err(|error| error.to_string())?;
    let mut child = pair
        .slave
        .spawn_command(command)
        .map_err(|error| error.to_string())?;
    drop(pair.slave);
    let killer = child.clone_killer();
    let exit = Arc::new(Mutex::new(None));
    let child_exit = Arc::clone(&exit);
    let (to_pty, from_ui) = mpsc::sync_channel::<Vec<u8>>(64);
    let (to_ui, from_pty) = mpsc::sync_channel(16);
    std::thread::spawn(move || {
        for value in from_ui {
            if writer
                .write_all(&value)
                .and_then(|_| writer.flush())
                .is_err()
            {
                break;
            }
        }
    });
    let output_ctx = ctx.clone();
    std::thread::spawn(move || {
        let mut buffer = [0; 8192];
        loop {
            match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(len) => {
                    if to_ui.send(buffer[..len].to_vec()).is_err() {
                        break;
                    }
                    output_ctx.request_repaint();
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        drop(to_ui);
        output_ctx.request_repaint();
    });
    std::thread::spawn(move || {
        let code = child.wait().map(|status| status.exit_code()).unwrap_or(1);
        *child_exit.lock().unwrap() = Some(code);
        ctx.request_repaint();
    });
    Ok(Session {
        master: pair.master,
        input: to_pty,
        output: from_pty,
        pending: Vec::new(),
        offset: 0,
        closed: false,
        killer,
        exit,
        _startup_files: startup_files,
    })
}
