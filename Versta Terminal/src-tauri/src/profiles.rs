use crate::environment;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

pub type Variables = Vec<(OsString, OsString)>;

#[derive(Clone)]
pub struct Profile {
    pub id: String,
    pub label: String,
    pub description: String,
    pub executable: PathBuf,
    pub args: Vec<OsString>,
    pub guest: bool,
}

fn profile(
    id: &str,
    label: &str,
    description: &str,
    executable: PathBuf,
    args: &[&str],
) -> Profile {
    Profile {
        id: id.into(),
        label: label.into(),
        description: description.into(),
        executable,
        args: args.iter().map(OsString::from).collect(),
        guest: false,
    }
}

pub fn value<'a>(env: &'a Variables, name: &str) -> Option<&'a OsStr> {
    env.iter()
        .find(|(key, _)| {
            if cfg!(windows) {
                key.to_string_lossy().eq_ignore_ascii_case(name)
            } else {
                key == name
            }
        })
        .map(|(_, value)| value.as_os_str())
}

pub fn add_helper_to_path(variables: &mut Variables, path: &Path) -> Result<(), String> {
    let existing = value(variables, "PATH").unwrap_or_default();
    let dirs = std::iter::once(path.to_owned()).chain(
        std::env::split_paths(existing)
            .filter(|directory| !directory.as_os_str().is_empty() && directory != path),
    );
    let path = std::env::join_paths(dirs).map_err(|error| error.to_string())?;
    variables.retain(|(key, _)| {
        if cfg!(windows) {
            !key.to_string_lossy().eq_ignore_ascii_case("PATH")
        } else {
            key != "PATH"
        }
    });
    variables.push(("PATH".into(), path));
    Ok(())
}

#[cfg(windows)]
pub fn available(env: &Variables) -> Vec<Profile> {
    use std::os::windows::process::CommandExt;

    let root = value(env, "SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let system = root.join("System32");
    let resolve =
        |name| environment::resolve(OsStr::new(name), value(env, "PATH"), value(env, "PATHEXT"));
    let mut list = Vec::new();
    let pwsh = resolve("pwsh.exe").or_else(|| {
        let standard = PathBuf::from(value(env, "ProgramFiles")?).join(r"PowerShell\7\pwsh.exe");
        standard.is_file().then_some(standard)
    });
    if let Some(executable) = pwsh {
        list.push(profile(
            "pwsh",
            "PowerShell 7",
            "PowerShell",
            executable,
            &["-NoLogo"],
        ));
    }
    let powershell = system.join(r"WindowsPowerShell\v1.0\powershell.exe");
    if powershell.is_file() {
        list.push(profile(
            "powershell",
            "Windows PowerShell",
            "PowerShell 5.1",
            powershell,
            &["-NoLogo"],
        ));
    }
    let cmd = system.join("cmd.exe");
    if cmd.is_file() {
        list.push(profile("cmd", "Command Prompt", "cmd.exe", cmd, &[]));
    }

    let wsl = system.join("wsl.exe");
    if let Ok(result) = std::process::Command::new(&wsl)
        .args(["--list", "--quiet"])
        .creation_flags(0x0800_0000)
        .output()
    {
        if result.status.success() {
            let names = if result.stdout.contains(&0) {
                String::from_utf16_lossy(
                    &result
                        .stdout
                        .chunks_exact(2)
                        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                        .collect::<Vec<_>>(),
                )
            } else {
                String::from_utf8_lossy(&result.stdout).into_owned()
            };
            for name in names
                .lines()
                .map(|line| line.trim().trim_start_matches('\u{feff}'))
            {
                if name.is_empty() || name.starts_with("docker-desktop") {
                    continue;
                }
                let mut distro = profile(
                    &format!("wsl:{name}"),
                    name,
                    "WSL",
                    wsl.clone(),
                    &["--distribution", name],
                );
                distro.guest = true;
                list.push(distro);
            }
        }
    }
    list
}

#[cfg(not(windows))]
pub fn available(env: &Variables) -> Vec<Profile> {
    let fallback = if Path::new("/bin/zsh").is_file() {
        "/bin/zsh"
    } else {
        "/bin/bash"
    };
    let shell = value(env, "SHELL")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute() && path.is_file())
        .unwrap_or_else(|| PathBuf::from(fallback));
    let mut list = vec![profile(
        "login",
        "Login shell",
        shell.to_string_lossy().as_ref(),
        shell.clone(),
        &["-l", "-i"],
    )];
    for (name, label) in [("zsh", "Zsh"), ("bash", "Bash"), ("fish", "Fish")] {
        let path = PathBuf::from(format!("/bin/{name}"));
        let candidate = environment::resolve(OsStr::new(name), value(env, "PATH"), None)
            .or_else(|| path.is_file().then_some(path));
        if let Some(executable) = candidate {
            if executable != shell {
                list.push(profile(name, label, name, executable, &["-l", "-i"]));
            }
        }
    }
    list
}

pub fn variables(inherit: bool) -> Variables {
    #[cfg(windows)]
    if !inherit {
        if let Some(fresh) = windows_environment() {
            return fresh;
        }
    }
    let _ = inherit;
    std::env::vars_os().collect()
}

#[cfg(windows)]
fn windows_environment() -> Option<Variables> {
    use std::os::windows::ffi::OsStringExt;
    use std::ptr::null_mut;
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        Security::{TOKEN_DUPLICATE, TOKEN_QUERY},
        System::{
            Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock},
            Threading::{GetCurrentProcess, OpenProcessToken},
        },
    };

    // The block returned by Windows is UTF-16, with a final empty record.
    unsafe {
        let mut token = null_mut();
        if OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_QUERY | TOKEN_DUPLICATE,
            &mut token,
        ) == 0
        {
            return None;
        }
        let mut block = null_mut();
        let result = CreateEnvironmentBlock(&mut block, token, 0);
        CloseHandle(token);
        if result == 0 || block.is_null() {
            return None;
        }
        let mut entry = block.cast::<u16>();
        let mut result = Vec::new();
        while *entry != 0 {
            let len = (0..).take_while(|offset| *entry.add(*offset) != 0).count();
            let chars = std::slice::from_raw_parts(entry, len);
            if let Some(split) = chars
                .iter()
                .enumerate()
                .skip(1)
                .find_map(|(i, char)| (*char == b'=' as u16).then_some(i))
            {
                if !chars.starts_with(&[b'=' as u16]) {
                    result.push((
                        OsString::from_wide(&chars[..split]),
                        OsString::from_wide(&chars[split + 1..]),
                    ));
                }
            }
            entry = entry.add(len + 1);
        }
        DestroyEnvironmentBlock(block);
        Some(result)
    }
}
