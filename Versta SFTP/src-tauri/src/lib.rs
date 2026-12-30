mod archive;
mod events;
mod keygen;
mod local_fs;
mod media;
mod secrets;
mod setup_window;
mod sftp;
mod store;
mod types;
mod updater;
mod util;

use serde_json::{Map, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::Instant;
use tauri::{AppHandle, Manager, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use types::{
    ArchiveListing, FileEntry, FileReadResult, GeneratedSshKeyResult, HostConfig, MediaPreviewUrl,
    SecurityInfo, TransferProgress, UpdateState,
};

type Res<T> = Result<T, String>;

#[tauri::command]
fn finish_setup_without_server(preferences: Map<String, Value>) -> Res<()> {
    store::finish_setup_without_server(preferences)
}

// --- Transfer progress, throttled per transfer like the Electron build ---

struct LastSent {
    at: Instant,
    direction: &'static str,
    files: Option<u64>,
    total_files: Option<u64>,
}

static LAST_PROGRESS: LazyLock<Mutex<HashMap<String, LastSent>>> = LazyLock::new(Default::default);

fn send_progress(progress: TransferProgress) {
    {
        let mut last = LAST_PROGRESS.lock().unwrap();
        if progress.done {
            last.remove(&progress.id);
        } else {
            if let Some(prev) = last.get(&progress.id) {
                if prev.at.elapsed().as_millis() < 100
                    && prev.direction == progress.direction
                    && prev.files == progress.files_transferred
                    && prev.total_files == progress.total_files
                {
                    return;
                }
            }
            last.insert(
                progress.id.clone(),
                LastSent {
                    at: Instant::now(),
                    direction: progress.direction,
                    files: progress.files_transferred,
                    total_files: progress.total_files,
                },
            );
        }
    }
    events::emit("transfer:progress", progress);
}

struct Transfer {
    id: String,
    direction: &'static str,
    file_name: String,
    source: String,
    dest: String,
    with_files: bool,
}

impl Transfer {
    fn new(
        direction: &'static str,
        file_name: &str,
        source: &str,
        dest: &str,
        with_files: bool,
    ) -> Self {
        Transfer {
            id: uuid::Uuid::new_v4().to_string(),
            direction,
            file_name: file_name.into(),
            source: source.into(),
            dest: dest.into(),
            with_files,
        }
    }

    fn send(
        &self,
        direction: &'static str,
        bytes: u64,
        total: u64,
        files: Option<(u64, u64)>,
        done: bool,
        error: Option<String>,
    ) {
        let files = if self.with_files {
            files.or(Some((0, 0)))
        } else {
            None
        };
        send_progress(TransferProgress {
            id: self.id.clone(),
            direction,
            file_name: self.file_name.clone(),
            source_path: self.source.clone(),
            dest_path: self.dest.clone(),
            bytes_transferred: bytes,
            total_bytes: total,
            files_transferred: files.map(|f| f.0),
            total_files: files.map(|f| f.1),
            done,
            error,
        });
    }

    fn progress(&self, bytes: u64, total: u64) {
        self.send(self.direction, bytes, total, None, false, None);
    }

    fn progress_files(&self, bytes: u64, total: u64, files: u64, total_files: u64) {
        self.send(
            self.direction,
            bytes,
            total,
            Some((files, total_files)),
            false,
            None,
        );
    }

    fn finish(&self, result: &Res<()>, total: u64, files: Option<(u64, u64)>) {
        match result {
            Ok(()) => self.send(
                self.direction,
                total,
                total,
                files.map(|f| (f.1, f.1)),
                true,
                None,
            ),
            Err(e) => self.send(self.direction, 0, total, files, true, Some(e.clone())),
        }
    }
}

// --- Hosts, groups, settings ---

#[tauri::command]
fn hosts_list() -> Vec<HostConfig> {
    store::get_hosts()
}

#[tauri::command]
fn hosts_save(host: HostConfig) -> Res<HostConfig> {
    store::save_host(host)
}

#[tauri::command]
fn hosts_delete(id: String) -> Res<()> {
    store::delete_host(&id)
}

#[tauri::command]
fn groups_list() -> Vec<Value> {
    store::get_groups()
}

#[tauri::command]
fn groups_save(group: Value) -> Res<()> {
    store::save_group(group)
}

#[tauri::command]
fn groups_delete(id: String) -> Res<()> {
    store::delete_group(&id)
}

#[tauri::command]
fn theme_get() -> String {
    store::get_settings()
        .get("themeId")
        .and_then(|v| v.as_str())
        .unwrap_or("black")
        .to_string()
}

#[tauri::command]
fn theme_set(window: WebviewWindow, theme_id: String) -> Res<()> {
    let mut patch = Map::new();
    patch.insert("themeId".into(), Value::String(theme_id.clone()));
    store::set_settings(patch)?;
    if window.is_decorated().unwrap_or(false) {
        setup_window::apply_workspace_theme(&window, &theme_id).map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[tauri::command]
fn settings_get() -> Map<String, Value> {
    store::get_settings()
}

#[tauri::command]
fn settings_set(patch: Map<String, Value>) -> Res<Map<String, Value>> {
    let reschedule = patch.contains_key("autoCheckUpdates");
    let settings = store::set_settings(patch)?;
    if reschedule {
        updater::schedule(
            settings
                .get("autoCheckUpdates")
                .and_then(|v| v.as_bool())
                .unwrap_or(true),
        );
    }
    Ok(settings)
}

// --- Updates ---

#[tauri::command]
fn updates_get_state() -> UpdateState {
    updater::state()
}

#[tauri::command]
async fn updates_check() -> UpdateState {
    updater::check().await
}

#[tauri::command]
fn updates_install(app: AppHandle) -> Res<()> {
    if updater::state().status != "downloaded" {
        return Ok(());
    }
    updater::install(&app)
}

// --- SFTP ---

/// Edit forms leave unchanged secrets blank, so fill them from the saved host.
fn with_saved_secrets(mut host: HostConfig) -> Res<HostConfig> {
    if let Some(saved) = store::get_host_with_secrets(&host.id)? {
        if saved.auth_method == host.auth_method {
            host.password = host.password.filter(|p| !p.is_empty()).or(saved.password);
            host.passphrase = host
                .passphrase
                .filter(|p| !p.is_empty())
                .or(saved.passphrase);
        }
    }
    Ok(host)
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Connected {
    session_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    security: Option<SecurityInfo>,
}

#[derive(serde::Serialize)]
struct SavedConnection {
    #[serde(flatten)]
    connection: Connected,
    host: HostConfig,
    entries: Vec<FileEntry>,
}

#[tauri::command]
async fn sftp_test_connection(host: HostConfig) -> Res<()> {
    let host = with_saved_secrets(host)?;
    let id = uuid::Uuid::new_v4().to_string();
    let result = sftp::connect(&id, &host).await;
    sftp::disconnect(&id).await;
    result
}

#[tauri::command]
async fn sftp_generate_ssh_key(host: HostConfig, password: String) -> Res<GeneratedSshKeyResult> {
    keygen::generate(host, password).await
}

#[tauri::command]
async fn sftp_connect(host_id: String) -> Res<Connected> {
    let host = store::get_host_with_secrets(&host_id)?.ok_or("Host not found")?;
    // A session id of its own lets several tabs use the same host.
    let session_id = uuid::Uuid::new_v4().to_string();
    sftp::connect(&session_id, &host).await?;
    if let Err(error) = store::touch_host_connected(&host_id) {
        log::error!("{error}");
    }
    let security = sftp::security_info(&session_id);
    Ok(Connected {
        session_id,
        security,
    })
}

#[tauri::command]
async fn sftp_connect_and_save(
    mut host: HostConfig,
    preferences: Map<String, Value>,
) -> Res<SavedConnection> {
    let session_id = uuid::Uuid::new_v4().to_string();
    sftp::connect(&session_id, &host).await?;
    let result = async {
        let path = host.remote_path.as_deref().unwrap_or("/");
        let entries = sftp::list(&session_id, path).await?;
        host.last_connected_at = Some(types::now_ms());
        let host = store::save_setup_host(host, preferences)?;
        let connection = Connected {
            session_id: session_id.clone(),
            security: sftp::security_info(&session_id),
        };
        Ok(SavedConnection {
            connection,
            host,
            entries,
        })
    }
    .await;
    if result.is_err() {
        sftp::disconnect(&session_id).await;
    }
    result
}

#[tauri::command]
async fn sftp_disconnect(session_id: String) {
    sftp::disconnect(&session_id).await;
}

#[tauri::command]
async fn sftp_list(session_id: String, remote_path: String) -> Res<Vec<FileEntry>> {
    sftp::list(&session_id, &remote_path).await
}

#[tauri::command]
async fn sftp_mkdir(session_id: String, remote_path: String) -> Res<()> {
    sftp::mkdir(&session_id, &remote_path).await
}

#[tauri::command]
async fn sftp_delete(session_id: String, entry: FileEntry) -> Res<()> {
    sftp::remove(&session_id, &entry).await
}

#[tauri::command]
async fn sftp_rename(session_id: String, from_path: String, to_path: String) -> Res<()> {
    sftp::rename(&session_id, &from_path, &to_path).await
}

#[tauri::command]
async fn sftp_create_file(session_id: String, remote_path: String) -> Res<()> {
    sftp::create_file(&session_id, &remote_path).await
}

#[tauri::command]
async fn sftp_read_file(session_id: String, remote_path: String) -> Res<FileReadResult> {
    sftp::read_file(&session_id, &remote_path).await
}

#[tauri::command]
async fn sftp_write_file(session_id: String, remote_path: String, content: String) -> Res<()> {
    sftp::write_file(&session_id, &remote_path, &content).await
}

#[tauri::command]
async fn sftp_dir_size(session_id: String, remote_path: String) -> Res<u64> {
    sftp::dir_size(&session_id, &remote_path).await
}

fn preview_mime(path: &str) -> Res<&'static str> {
    util::image_mime_type(path)
        .or_else(|| util::video_mime_type(path))
        .ok_or_else(|| "This file format cannot be previewed as media.".to_string())
}

#[tauri::command]
async fn sftp_create_media_preview(
    session_id: String,
    remote_path: String,
) -> Res<MediaPreviewUrl> {
    let mime = preview_mime(&remote_path)?;
    let info = sftp::stat(&session_id, &remote_path).await?;
    if info.is_dir() {
        return Err("Preview is only available for files.".into());
    }
    let size = info.size.unwrap_or(0);
    Ok(media::create(
        media::Side::Remote {
            session_id,
            path: remote_path,
        },
        mime,
        size,
    ))
}

#[tauri::command]
fn media_preview_release(url: String) {
    media::release(&url);
}

fn temp_dir(prefix: &str) -> Res<PathBuf> {
    let dir = std::env::temp_dir().join(format!("{prefix}{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir).map_err(local_fs::io_err)?;
    Ok(dir)
}

fn remote_base_name(path: &str) -> String {
    path.trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("archive")
        .to_string()
}

fn is_zip(path: &str) -> bool {
    path.to_lowercase().ends_with(".zip")
}

/// Downloads a remote archive into a temporary folder that is removed afterwards.
async fn with_downloaded<T, F, Fut>(
    session_id: &str,
    archive_path: &str,
    prefix: &str,
    run: F,
) -> Res<T>
where
    F: FnOnce(PathBuf, PathBuf) -> Fut,
    Fut: std::future::Future<Output = Res<T>>,
{
    let root = temp_dir(prefix)?;
    let name = remote_base_name(archive_path);
    if !util::is_safe_segment(&name) {
        return Err(format!("Unsafe file name from the server: {name}"));
    }
    let file = root.join(&name);
    let result = async {
        sftp::download(session_id, archive_path, &file, &|_, _| {}).await?;
        run(file.clone(), root.clone()).await
    }
    .await;
    let _ = tokio::fs::remove_dir_all(&root).await;
    result
}

#[tauri::command]
async fn sftp_archive_list(session_id: String, archive_path: String) -> Res<ArchiveListing> {
    if is_zip(&archive_path) {
        let size = sftp::stat(&session_id, &archive_path)
            .await?
            .size
            .unwrap_or(0);
        let read = |s, e| sftp::read_range(&session_id, &archive_path, s, e);
        return archive::list_remote_zip(size, read).await;
    }
    with_downloaded(&session_id, &archive_path, "versta-preview-", |file, _| {
        archive::list_archive(file)
    })
    .await
}

#[tauri::command]
async fn sftp_archive_read_file(
    session_id: String,
    archive_path: String,
    internal_path: String,
) -> Res<FileReadResult> {
    if is_zip(&archive_path) {
        let size = sftp::stat(&session_id, &archive_path)
            .await?
            .size
            .unwrap_or(0);
        let read = |s, e| sftp::read_range(&session_id, &archive_path, s, e);
        return archive::read_remote_zip_file(size, read, &internal_path).await;
    }
    with_downloaded(&session_id, &archive_path, "versta-entry-", |file, _| {
        archive::read_archive_file(file, internal_path)
    })
    .await
}

#[tauri::command]
async fn sftp_archive_extract(session_id: String, archive_path: String) -> Res<String> {
    let sid = session_id.clone();
    let path = archive_path.clone();
    with_downloaded(
        &session_id,
        &archive_path,
        "versta-extract-",
        |file, root| async move {
            let contents = root.join("contents");
            archive::extract_archive(file, contents.clone()).await?;
            let parent = sftp::remote_dirname(&path);
            let base = archive::archive_stem(&remote_base_name(&path));
            let existing: std::collections::HashSet<String> = sftp::list(&sid, &parent)
                .await?
                .into_iter()
                .map(|e| e.name)
                .collect();
            let mut folder = base.clone();
            let mut index = 2;
            while existing.contains(&folder) {
                folder = format!("{base} ({index})");
                index += 1;
            }
            let destination = sftp::join_remote(&parent, &folder);
            sftp::upload_entry(&sid, &contents, &destination, &|_, _, _, _| {}).await?;
            Ok(destination)
        },
    )
    .await
}

#[tauri::command]
async fn sftp_upload(
    session_id: String,
    local_path: String,
    remote_path: String,
    file_name: String,
) -> Res<()> {
    let t = Transfer::new("upload", &file_name, &local_path, &remote_path, false);
    t.progress(0, 0);
    let total = Mutex::new(0u64);
    let result = sftp::upload(
        &session_id,
        Path::new(&local_path),
        &remote_path,
        &|sent, all| {
            *total.lock().unwrap() = all;
            t.progress(sent, all);
        },
    )
    .await;
    t.finish(&result, *total.lock().unwrap(), None);
    result
}

#[tauri::command]
async fn sftp_download(
    session_id: String,
    remote_path: String,
    local_path: String,
    file_name: String,
) -> Res<()> {
    if !util::is_safe_segment(&file_name) {
        return Err(format!("Unsafe file name from the server: {file_name}"));
    }
    let t = Transfer::new("download", &file_name, &remote_path, &local_path, false);
    t.progress(0, 0);
    let total = Mutex::new(0u64);
    let result = sftp::download(
        &session_id,
        &remote_path,
        Path::new(&local_path),
        &|got, all| {
            *total.lock().unwrap() = all;
            t.progress(got, all);
        },
    )
    .await;
    t.finish(&result, *total.lock().unwrap(), None);
    result
}

#[tauri::command]
async fn sftp_copy_remote_file(
    source_session_id: String,
    source_remote_path: String,
    dest_session_id: String,
    dest_remote_path: String,
    file_name: String,
) -> Res<()> {
    if !util::is_safe_segment(&file_name) {
        return Err(format!("Unsafe file name from the server: {file_name}"));
    }
    let t = Transfer::new(
        "upload",
        &file_name,
        &source_remote_path,
        &dest_remote_path,
        false,
    );
    t.progress(0, 0);
    let root = temp_dir("sftp-copy-")?;
    let temp = root.join(&file_name);
    let total = Mutex::new(0u64);
    let result = async {
        sftp::download(&source_session_id, &source_remote_path, &temp, &|_, _| {}).await?;
        sftp::upload(&dest_session_id, &temp, &dest_remote_path, &|sent, all| {
            *total.lock().unwrap() = all;
            t.progress(sent, all);
        })
        .await
    }
    .await;
    let _ = tokio::fs::remove_dir_all(&root).await;
    t.finish(&result, *total.lock().unwrap(), None);
    result
}

#[tauri::command]
async fn sftp_upload_entry(
    session_id: String,
    local_path: String,
    remote_path: String,
    file_name: String,
) -> Res<()> {
    let t = Transfer::new("upload", &file_name, &local_path, &remote_path, true);
    let last = Mutex::new((0u64, 0u64, 0u64));
    let result = sftp::upload_entry(
        &session_id,
        Path::new(&local_path),
        &remote_path,
        &|bytes, total, files, total_files| {
            *last.lock().unwrap() = (total, files, total_files);
            t.progress_files(bytes, total, files, total_files);
        },
    )
    .await;
    let (total, files, total_files) = *last.lock().unwrap();
    t.finish(&result, total, Some((files, total_files)));
    result
}

#[tauri::command]
async fn sftp_download_entry(
    session_id: String,
    remote_path: String,
    local_path: String,
    file_name: String,
    is_directory: bool,
) -> Res<()> {
    if !util::is_safe_segment(&file_name) {
        return Err(format!("Unsafe name from the server: {file_name}"));
    }
    let t = Transfer::new("download", &file_name, &remote_path, &local_path, true);
    let last = Mutex::new((0u64, 0u64, 0u64));
    let result = sftp::download_entry(
        &session_id,
        &remote_path,
        Path::new(&local_path),
        is_directory,
        &|bytes, total, files, total_files| {
            *last.lock().unwrap() = (total, files, total_files);
            t.progress_files(bytes, total, files, total_files);
        },
    )
    .await;
    let (total, files, total_files) = *last.lock().unwrap();
    t.finish(&result, total, Some((files, total_files)));
    result
}

#[tauri::command]
async fn sftp_copy_remote_entry(
    source_session_id: String,
    source_remote_path: String,
    dest_session_id: String,
    dest_remote_path: String,
    file_name: String,
    is_directory: bool,
) -> Res<()> {
    if !util::is_safe_segment(&file_name) {
        return Err(format!("Unsafe name from the server: {file_name}"));
    }
    let t = Transfer::new(
        "upload",
        &file_name,
        &source_remote_path,
        &dest_remote_path,
        false,
    );
    t.progress(0, 0);
    let root = temp_dir("sftp-copy-")?;
    let temp = root.join(&file_name);
    let total = Mutex::new(0u64);
    let result = async {
        sftp::download_entry(
            &source_session_id,
            &source_remote_path,
            &temp,
            is_directory,
            &|bytes, all, _, _| {
                *total.lock().unwrap() = all;
                t.send("download", bytes, all, None, false, None);
            },
        )
        .await?;
        sftp::upload_entry(
            &dest_session_id,
            &temp,
            &dest_remote_path,
            &|bytes, all, _, _| {
                *total.lock().unwrap() = all;
                t.send("upload", bytes, all, None, false, None);
            },
        )
        .await
    }
    .await;
    let _ = tokio::fs::remove_dir_all(&root).await;
    t.finish(&result, *total.lock().unwrap(), None);
    result
}

// --- Local files ---

#[tauri::command]
async fn local_list(dir_path: String) -> Res<Vec<FileEntry>> {
    local_fs::list(dir_path).await
}

#[tauri::command]
fn local_home() -> String {
    local_fs::home()
}

#[tauri::command]
fn local_resolve_path(target_path: String) -> String {
    local_fs::resolve(&target_path)
}

#[tauri::command]
fn local_drives() -> Vec<String> {
    local_fs::drives()
}

#[tauri::command]
fn local_mkdir(dir_path: String) -> Res<()> {
    local_fs::mkdir(&dir_path)
}

#[tauri::command]
async fn local_delete(target_path: String) -> Res<()> {
    tokio::task::spawn_blocking(move || local_fs::delete(&target_path))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn local_rename(from_path: String, to_path: String) -> Res<()> {
    local_fs::rename(&from_path, &to_path)
}

#[tauri::command]
async fn local_copy_file(from_path: String, to_path: String) -> Res<()> {
    tokio::task::spawn_blocking(move || local_fs::copy_file(&from_path, &to_path))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn local_copy_entry(from_path: String, to_path: String) -> Res<()> {
    local_fs::copy_entry(from_path, to_path).await
}

#[tauri::command]
fn local_create_file(file_path: String) -> Res<()> {
    local_fs::create_file(&file_path)
}

#[tauri::command]
async fn local_read_file(file_path: String) -> Res<FileReadResult> {
    local_fs::read_file(file_path).await
}

#[tauri::command]
fn local_create_media_preview(file_path: String) -> Res<MediaPreviewUrl> {
    let mime = preview_mime(&file_path)?;
    let meta = std::fs::metadata(&file_path).map_err(local_fs::io_err)?;
    if !meta.is_file() {
        return Err("Preview is only available for files.".into());
    }
    Ok(media::create(
        media::Side::Local(file_path),
        mime,
        meta.len(),
    ))
}

#[tauri::command]
fn local_write_file(file_path: String, content: String) -> Res<()> {
    local_fs::write_file(&file_path, &content)
}

#[tauri::command]
async fn local_dir_size(dir_path: String) -> Res<u64> {
    local_fs::dir_size(dir_path).await
}

#[tauri::command]
async fn local_archive_list(archive_path: String) -> Res<ArchiveListing> {
    archive::list_archive(PathBuf::from(archive_path)).await
}

#[tauri::command]
async fn local_archive_read_file(
    archive_path: String,
    internal_path: String,
) -> Res<FileReadResult> {
    archive::read_archive_file(PathBuf::from(archive_path), internal_path).await
}

#[tauri::command]
async fn local_archive_extract(archive_path: String) -> Res<String> {
    let archive_path = PathBuf::from(archive_path);
    let destination = archive::unique_local_extraction_path(&archive_path)?;
    archive::extract_archive(archive_path, destination.clone()).await?;
    Ok(destination.to_string_lossy().into_owned())
}

// --- Dialogs and window ---

#[tauri::command]
async fn dialog_pick_private_key(window: WebviewWindow) -> Option<String> {
    let picked = window
        .dialog()
        .file()
        .set_parent(&window)
        .blocking_pick_file()?;
    picked
        .into_path()
        .ok()
        .map(|p| p.to_string_lossy().into_owned())
}

#[tauri::command]
async fn dialog_pick_local_dir(window: WebviewWindow) -> Option<String> {
    let picked = window
        .dialog()
        .file()
        .set_parent(&window)
        .blocking_pick_folder()?;
    picked
        .into_path()
        .ok()
        .map(|p| p.to_string_lossy().into_owned())
}

#[tauri::command]
async fn dialog_pick_local_files(window: WebviewWindow) -> Res<Vec<FileEntry>> {
    let picked = window
        .dialog()
        .file()
        .set_parent(&window)
        .blocking_pick_files()
        .unwrap_or_default();
    picked
        .into_iter()
        .map(|file| {
            let path = file.into_path().map_err(|error| error.to_string())?;
            local_fs::file_entry(&path).map_err(|error| error.to_string())
        })
        .collect()
}

fn focus_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

pub fn run() {
    tauri::Builder::default()
        // Register first so a second launch only focuses the existing window.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| focus_main(app)))
        .plugin(tauri_plugin_dialog::init())
        .register_asynchronous_uri_scheme_protocol(media::SCHEME, |_ctx, request, responder| {
            tauri::async_runtime::spawn(
                async move { responder.respond(media::handle(request).await) },
            );
        })
        .setup(|app| {
            let profile = store::profile_dir();
            secrets::init(&profile);
            store::init(profile).map_err(std::io::Error::other)?;
            let settings = store::get_settings();
            let needs_setup = store::setup_reset_marker().is_file()
                || (store::get_hosts().is_empty()
                    && settings.get("setupCompleted").and_then(Value::as_bool) != Some(true));
            if let Some(window) = app.get_webview_window("main") {
                app.manage(setup_window::initialize(&window, needs_setup)?);
            }
            events::init(app.handle().clone());
            updater::schedule(
                settings
                    .get("autoCheckUpdates")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true),
            );
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            setup_window::setup_requested_on_launch,
            setup_window::resize_setup_window,
            setup_window::drag_setup_window,
            finish_setup_without_server,
            hosts_list,
            hosts_save,
            hosts_delete,
            groups_list,
            groups_save,
            groups_delete,
            theme_get,
            theme_set,
            settings_get,
            settings_set,
            updates_get_state,
            updates_check,
            updates_install,
            sftp_test_connection,
            sftp_generate_ssh_key,
            sftp_connect,
            sftp_connect_and_save,
            sftp_disconnect,
            sftp_list,
            sftp_mkdir,
            sftp_delete,
            sftp_rename,
            sftp_create_file,
            sftp_read_file,
            sftp_write_file,
            sftp_dir_size,
            sftp_create_media_preview,
            media_preview_release,
            sftp_archive_list,
            sftp_archive_read_file,
            sftp_archive_extract,
            sftp_upload,
            sftp_download,
            sftp_copy_remote_file,
            sftp_upload_entry,
            sftp_download_entry,
            sftp_copy_remote_entry,
            local_list,
            local_home,
            local_resolve_path,
            local_drives,
            local_mkdir,
            local_delete,
            local_rename,
            local_copy_file,
            local_copy_entry,
            local_create_file,
            local_read_file,
            local_create_media_preview,
            local_write_file,
            local_dir_size,
            local_archive_list,
            local_archive_read_file,
            local_archive_extract,
            dialog_pick_private_key,
            dialog_pick_local_dir,
            dialog_pick_local_files,
        ])
        .build(tauri::generate_context!())
        .expect("error while building VerstaSFTP")
        .run(|_app, event| {
            if let tauri::RunEvent::Exit = event {
                tauri::async_runtime::block_on(sftp::disconnect_all());
            }
        });
}
