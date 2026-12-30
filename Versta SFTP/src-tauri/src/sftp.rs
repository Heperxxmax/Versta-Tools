//! SFTP sessions over russh. Behaviour mirrors the Electron build's sftpManager:
//! host keys are pinned on first use, transfers go through `.part` files and are
//! retried, and names reported by the server are checked before touching disk.

use crate::store;
use crate::types::{AuthMethod, FileEntry, FileReadResult, HostConfig, SecurityInfo};
use crate::util::{
    data_url, decode_text, image_mime_type, is_image_name, is_safe_segment, looks_binary,
};
use russh::client::{self, Handle};
use russh::keys::agent::client::AgentClient;
use russh::keys::{PrivateKeyWithHashAlg, PublicKeyBase64, PublicKeyOrCertificate};
use russh_sftp::client::SftpSession;
use russh_sftp::protocol::{FileAttributes, OpenFlags};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

const MAX_PREVIEW_BYTES: u64 = 25 * 1024 * 1024;
const MAX_EDIT_BYTES: usize = 5 * 1024 * 1024;
const MAX_DIR_SCAN_ENTRIES: usize = 20_000;
const TRANSFER_RETRIES: u32 = 2;
const RETRY_BASE_DELAY_MS: u64 = 800;
const CHUNK: usize = 256 * 1024;

pub struct Session {
    ssh: Handle<Client>,
    pub sftp: SftpSession,
    pub security: Option<SecurityInfo>,
}

static SESSIONS: LazyLock<Mutex<HashMap<String, Arc<Session>>>> = LazyLock::new(Default::default);

pub struct Client {
    endpoint: String,
    mismatch: Arc<AtomicBool>,
    security: Arc<Mutex<Option<SecurityInfo>>>,
}

impl client::Handler for Client {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        server_key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let key = match server_key {
            PublicKeyOrCertificate::PublicKey { key, .. } => key.clone(),
            PublicKeyOrCertificate::Certificate(cert) => {
                russh::keys::PublicKey::from(cert.public_key().clone())
            }
        };
        // Same fingerprint the Electron build pinned: hex SHA-256 of the key blob.
        let hash = hex::encode(Sha256::digest(key.public_key_bytes()));
        self.security
            .lock()
            .unwrap()
            .get_or_insert_with(|| SecurityInfo {
                kex: String::new(),
                cipher: String::new(),
                host_key_type: key.algorithm().to_string(),
            });
        let matches = store::verify_host_key(&self.endpoint, &hash)
            .map_err(std::io::Error::other)?;
        if !matches {
            self.mismatch.store(true, Ordering::SeqCst);
        }
        Ok(matches)
    }

    async fn kex_done(
        &mut self,
        _shared_secret: Option<&[u8]>,
        names: &russh::Names,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        let mut security = self.security.lock().unwrap();
        let info = security.get_or_insert_with(|| SecurityInfo {
            kex: String::new(),
            cipher: String::new(),
            host_key_type: String::new(),
        });
        info.kex = names.kex.as_ref().to_string();
        info.cipher = names.cipher.as_ref().to_string();
        info.host_key_type = names.key.to_string();
        Ok(())
    }
}

fn get(session_id: &str) -> Result<Arc<Session>, String> {
    SESSIONS
        .lock()
        .unwrap()
        .get(session_id)
        .cloned()
        .ok_or_else(|| "Not connected".to_string())
}

pub fn security_info(session_id: &str) -> Option<SecurityInfo> {
    SESSIONS
        .lock()
        .unwrap()
        .get(session_id)
        .and_then(|s| s.security.clone())
}

fn host_key_changed() -> String {
    "The server host key has changed since the last trusted connection. This may be a man-in-the-middle attack, so the connection was stopped. If the change is legitimate (the server was reinstalled or its keys changed), delete the saved host key and connect again.".into()
}

fn ssh_config() -> Arc<client::Config> {
    Arc::new(client::Config {
        // Keep idle sessions and long transfers alive through NAT and firewalls;
        // give up after about a minute of silence.
        keepalive_interval: Some(Duration::from_secs(20)),
        keepalive_max: 3,
        inactivity_timeout: None,
        nodelay: true,
        ..Default::default()
    })
}

async fn open_ssh(host: &HostConfig) -> Result<(Handle<Client>, Option<SecurityInfo>), String> {
    let endpoint = host.endpoint();
    let mismatch = Arc::new(AtomicBool::new(false));
    let security = Arc::new(Mutex::new(None));
    let mut last_error = String::new();
    // Retry the first connection a couple of times for flaky links.
    for attempt in 0..3u32 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(1500)).await;
        }
        let handler = Client {
            endpoint: endpoint.clone(),
            mismatch: mismatch.clone(),
            security: security.clone(),
        };
        let addr = (host.address.as_str(), host.port_or_default());
        match tokio::time::timeout(
            Duration::from_secs(15),
            client::connect(ssh_config(), addr, handler),
        )
        .await
        {
            Ok(Ok(handle)) => {
                let info = security.lock().unwrap().clone();
                return Ok((handle, info));
            }
            Ok(Err(_)) if mismatch.load(Ordering::SeqCst) => return Err(host_key_changed()),
            Ok(Err(err)) => last_error = describe_network_error(&err.to_string()),
            Err(_) => last_error = "Timed out while waiting for the server to respond.".into(),
        }
    }
    Err(last_error)
}

fn describe_network_error(message: &str) -> String {
    let lower = message.to_lowercase();
    if lower.contains("refused") {
        "The server refused the connection. Check the address and port.".into()
    } else if lower.contains("no such host")
        || lower.contains("not known")
        || lower.contains("failed to lookup")
    {
        "Could not find the server. Check the address.".into()
    } else if lower.contains("timed out") {
        "Timed out while waiting for the server to respond.".into()
    } else {
        format!("Could not connect to the server: {message}")
    }
}

async fn authenticate(handle: &mut Handle<Client>, host: &HostConfig) -> Result<(), String> {
    let user = host.username.clone();
    let accepted = match host.auth_method {
        AuthMethod::Password => {
            let password = host.password.clone().filter(|p| !p.is_empty()).ok_or(
                "For this connection no password is saved. Open the server settings and enter it.",
            )?;
            handle
                .authenticate_password(user, password)
                .await
                .map_err(|e| e.to_string())?
                .success()
        }
        AuthMethod::PrivateKey => {
            let path = host
                .private_key_path
                .clone()
                .filter(|p| !p.is_empty())
                .ok_or("For key sign-in, choose a private SSH key file in the server settings.")?;
            let text = std::fs::read_to_string(&path)
                .map_err(|_| format!("Could not read the SSH key file: {path}"))?;
            let key = russh::keys::decode_secret_key(
                &text,
                host.passphrase.as_deref().filter(|p| !p.is_empty()),
            )
            .map_err(|_| {
                "Could not decrypt the SSH key. Check the passphrase and the key file format."
                    .to_string()
            })?;
            let hash = handle
                .best_supported_rsa_hash()
                .await
                .map_err(|e| e.to_string())?
                .flatten();
            let attempt = handle
                .authenticate_publickey(user, PrivateKeyWithHashAlg::new(Arc::new(key), hash))
                .await
                .map_err(|e| e.to_string())?;
            if !attempt.success() {
                return Err("The server rejected the SSH key. Check the username, the chosen key and that its public part is in ~/.ssh/authorized_keys on the server.".into());
            }
            true
        }
        AuthMethod::Agent => authenticate_with_agent(handle, host).await?,
    };
    if accepted {
        return Ok(());
    }
    Err(match host.auth_method {
        AuthMethod::Password => "The server rejected the password. Check the username, the password and that password sign-in is allowed on the server.",
        _ => "The server rejected the keys from the SSH agent. Check that the key is loaded with ssh-add and added to the server.",
    }
    .into())
}

#[cfg(windows)]
async fn authenticate_with_agent(
    handle: &mut Handle<Client>,
    host: &HostConfig,
) -> Result<bool, String> {
    let configured = host
        .agent_path
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(str::to_string);
    let path = configured
        .or_else(|| {
            std::env::var("SSH_AUTH_SOCK")
                .ok()
                .filter(|p| !p.is_empty())
        })
        .unwrap_or_else(|| r"\\.\pipe\openssh-ssh-agent".to_string());
    let agent_error = || {
        "Could not connect to the SSH agent. Check that the service is running and the key was added with ssh-add.".to_string()
    };
    if path.eq_ignore_ascii_case("pageant") {
        let agent = AgentClient::connect_pageant()
            .await
            .map_err(|_| agent_error())?;
        return try_agent_keys(handle, host, agent).await;
    }
    let agent = AgentClient::connect_named_pipe(&path)
        .await
        .map_err(|_| agent_error())?;
    try_agent_keys(handle, host, agent).await
}

#[cfg(unix)]
async fn authenticate_with_agent(
    handle: &mut Handle<Client>,
    host: &HostConfig,
) -> Result<bool, String> {
    let path = host
        .agent_path
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .or_else(|| std::env::var("SSH_AUTH_SOCK").ok())
        .ok_or("SSH agent is not set up. Start ssh-agent or enter its socket path in the server settings.")?;
    let agent = AgentClient::connect_uds(&path).await.map_err(|_| {
        "Could not connect to the SSH agent. Check that the service is running and the key was added with ssh-add.".to_string()
    })?;
    try_agent_keys(handle, host, agent).await
}

async fn try_agent_keys<S>(
    handle: &mut Handle<Client>,
    host: &HostConfig,
    mut agent: AgentClient<S>,
) -> Result<bool, String>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let identities = agent.request_identities().await.map_err(|_| {
        "Could not connect to the SSH agent. Check that the service is running and the key was added with ssh-add.".to_string()
    })?;
    let hash = handle
        .best_supported_rsa_hash()
        .await
        .map_err(|e| e.to_string())?
        .flatten();
    for identity in identities {
        let russh::keys::agent::AgentIdentity::PublicKey { key, .. } = identity else {
            continue;
        };
        let hash_alg = if key.algorithm().is_rsa() { hash } else { None };
        if let Ok(result) = handle
            .authenticate_publickey_with(host.username.clone(), key, hash_alg, &mut agent)
            .await
        {
            if result.success() {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Connects, signs in and opens SFTP. Never leaves a half-open session behind.
pub async fn connect(session_id: &str, host: &HostConfig) -> Result<(), String> {
    let (mut handle, security) = open_ssh(host).await?;
    let result = async {
        authenticate(&mut handle, host).await?;
        let channel = handle
            .channel_open_session()
            .await
            .map_err(|e| e.to_string())?;
        channel
            .request_subsystem(true, "sftp")
            .await
            .map_err(|e| e.to_string())?;
        let sftp = SftpSession::new(channel.into_stream())
            .await
            .map_err(|e| format!("Could not start SFTP on the server: {e}"))?;
        sftp.set_timeout(30);
        Ok::<_, String>(sftp)
    }
    .await;
    match result {
        Ok(sftp) => {
            let session = Session {
                ssh: handle,
                sftp,
                security,
            };
            SESSIONS
                .lock()
                .unwrap()
                .insert(session_id.to_string(), Arc::new(session));
            Ok(())
        }
        Err(err) => {
            let _ = handle
                .disconnect(russh::Disconnect::ByApplication, "", "en")
                .await;
            Err(err)
        }
    }
}

pub async fn disconnect(session_id: &str) {
    let session = SESSIONS.lock().unwrap().remove(session_id);
    if let Some(session) = session {
        let _ = session.sftp.close().await;
        let _ = session
            .ssh
            .disconnect(russh::Disconnect::ByApplication, "", "en")
            .await;
    }
}

pub async fn disconnect_all() {
    let ids: Vec<String> = SESSIONS.lock().unwrap().keys().cloned().collect();
    for id in ids {
        disconnect(&id).await;
    }
}

fn err(e: impl std::fmt::Display) -> String {
    let text = e.to_string();
    let lower = text.to_lowercase();
    if lower.contains("no such file") {
        "The file or folder does not exist on the server.".into()
    } else if lower.contains("permission denied") {
        "The server denied access to this file or folder.".into()
    } else {
        text
    }
}

fn permissions_string(mode: u32) -> String {
    let bits = [
        (0o400, 'r'),
        (0o200, 'w'),
        (0o100, 'x'),
        (0o040, 'r'),
        (0o020, 'w'),
        (0o010, 'x'),
        (0o004, 'r'),
        (0o002, 'w'),
        (0o001, 'x'),
    ];
    bits.iter()
        .map(|(bit, c)| if mode & bit != 0 { *c } else { '-' })
        .collect()
}

pub fn join_remote(base: &str, name: &str) -> String {
    if base.ends_with('/') {
        format!("{base}{name}")
    } else {
        format!("{base}/{name}")
    }
}

pub fn remote_dirname(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    match trimmed.rfind('/') {
        Some(0) | None if trimmed.starts_with('/') => "/".into(),
        Some(index) => trimmed[..index].to_string(),
        None => ".".into(),
    }
}

struct RemoteItem {
    name: String,
    attrs: FileAttributes,
}

async fn read_dir(sftp: &SftpSession, path: &str) -> Result<Vec<RemoteItem>, String> {
    let entries = sftp.read_dir(path).await.map_err(err)?;
    Ok(entries
        .filter(|e| e.file_name() != "." && e.file_name() != "..")
        .map(|e| RemoteItem {
            name: e.file_name(),
            attrs: e.metadata(),
        })
        .collect())
}

pub async fn list(session_id: &str, remote_path: &str) -> Result<Vec<FileEntry>, String> {
    let session = get(session_id)?;
    let mut entries: Vec<FileEntry> = read_dir(&session.sftp, remote_path)
        .await?
        .into_iter()
        .map(|item| FileEntry {
            path: if remote_path == "/" {
                format!("/{}", item.name)
            } else {
                format!("{remote_path}/{}", item.name)
            },
            is_directory: item.attrs.is_dir(),
            is_symlink: item.attrs.is_symlink(),
            size: item.attrs.size.unwrap_or(0),
            modified_at: item.attrs.mtime.unwrap_or(0) as f64,
            permissions: item.attrs.permissions.map(permissions_string),
            name: item.name,
        })
        .collect();
    entries.sort_by(|a, b| {
        b.is_directory
            .cmp(&a.is_directory)
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(entries)
}

pub async fn dir_size(session_id: &str, remote_path: &str) -> Result<u64, String> {
    let session = get(session_id)?;
    let (mut total, mut scanned) = (0u64, 0usize);
    let mut stack = vec![remote_path.to_string()];
    while let Some(dir) = stack.pop() {
        if scanned >= MAX_DIR_SCAN_ENTRIES {
            break;
        }
        let Ok(items) = read_dir(&session.sftp, &dir).await else {
            continue;
        };
        for item in items {
            if scanned >= MAX_DIR_SCAN_ENTRIES {
                break;
            }
            scanned += 1;
            if item.attrs.is_symlink() {
                continue;
            }
            if item.attrs.is_dir() {
                stack.push(join_remote(&dir, &item.name));
            } else {
                total += item.attrs.size.unwrap_or(0);
            }
        }
    }
    Ok(total)
}

/// Creates the folder and any missing parents.
async fn mkdir_all(sftp: &SftpSession, path: &str) -> Result<(), String> {
    if let Ok(meta) = sftp.metadata(path).await {
        return if meta.is_dir() {
            Ok(())
        } else {
            Err(format!("A file named â€œ{path}â€ is in the way."))
        };
    }
    let parent = remote_dirname(path);
    if parent != path && parent != "." && parent != "/" {
        Box::pin(mkdir_all(sftp, &parent)).await?;
    }
    match sftp.create_dir(path).await {
        Ok(()) => Ok(()),
        // Another request may have created it in the meantime.
        Err(e) => match sftp.metadata(path).await {
            Ok(meta) if meta.is_dir() => Ok(()),
            _ => Err(err(e)),
        },
    }
}

pub async fn mkdir(session_id: &str, path: &str) -> Result<(), String> {
    mkdir_all(&get(session_id)?.sftp, path).await
}

async fn remove_tree(sftp: &SftpSession, path: &str) -> Result<(), String> {
    for item in read_dir(sftp, path).await? {
        let child = join_remote(path, &item.name);
        if item.attrs.is_dir() && !item.attrs.is_symlink() {
            Box::pin(remove_tree(sftp, &child)).await?;
        } else {
            sftp.remove_file(&child).await.map_err(err)?;
        }
    }
    sftp.remove_dir(path).await.map_err(err)
}

pub async fn remove(session_id: &str, entry: &FileEntry) -> Result<(), String> {
    let session = get(session_id)?;
    if entry.is_directory {
        remove_tree(&session.sftp, &entry.path).await
    } else {
        session.sftp.remove_file(&entry.path).await.map_err(err)
    }
}

pub async fn rename(session_id: &str, from: &str, to: &str) -> Result<(), String> {
    get(session_id)?.sftp.rename(from, to).await.map_err(err)
}

pub async fn create_file(session_id: &str, path: &str) -> Result<(), String> {
    let session = get(session_id)?;
    let file = session
        .sftp
        .open_with_flags(
            path,
            OpenFlags::CREATE | OpenFlags::TRUNCATE | OpenFlags::WRITE,
        )
        .await
        .map_err(err)?;
    drop(file);
    Ok(())
}

pub async fn stat(session_id: &str, path: &str) -> Result<FileAttributes, String> {
    get(session_id)?.sftp.metadata(path).await.map_err(err)
}

async fn read_all(sftp: &SftpSession, path: &str, limit: u64) -> Result<Vec<u8>, String> {
    let mut file = sftp.open(path).await.map_err(err)?;
    let mut data = Vec::new();
    (&mut file)
        .take(limit + 1)
        .read_to_end(&mut data)
        .await
        .map_err(err)?;
    Ok(data)
}

async fn write_all(sftp: &SftpSession, path: &str, data: &[u8]) -> Result<(), String> {
    let mut file = sftp
        .open_with_flags(
            path,
            OpenFlags::CREATE | OpenFlags::TRUNCATE | OpenFlags::WRITE,
        )
        .await
        .map_err(err)?;
    file.write_all(data).await.map_err(err)?;
    file.shutdown().await.map_err(err)
}

pub async fn read_file(session_id: &str, path: &str) -> Result<FileReadResult, String> {
    let session = get(session_id)?;
    let info = session.sftp.metadata(path).await.map_err(err)?;
    if info.is_dir() {
        return Err("Preview is only available for files.".into());
    }
    let size = info.size.unwrap_or(0);
    if size > MAX_PREVIEW_BYTES {
        return Ok(FileReadResult {
            kind: "too-large",
            size,
            ..Default::default()
        });
    }
    let data = read_all(&session.sftp, path, MAX_PREVIEW_BYTES).await?;
    Ok(file_result(path, size, &data))
}

pub fn file_result(name: &str, size: u64, data: &[u8]) -> FileReadResult {
    if is_image_name(name) {
        let mime = image_mime_type(name).unwrap_or("application/octet-stream");
        return FileReadResult {
            kind: "image",
            size,
            mime_type: Some(mime.into()),
            data_url: Some(data_url(mime, data)),
            ..Default::default()
        };
    }
    if looks_binary(data) {
        return FileReadResult {
            kind: "binary",
            size,
            ..Default::default()
        };
    }
    FileReadResult {
        kind: "text",
        size,
        text_content: Some(decode_text(data)),
        ..Default::default()
    }
}

pub async fn write_file(session_id: &str, path: &str, content: &str) -> Result<(), String> {
    if content.len() > MAX_EDIT_BYTES {
        return Err("The edited file exceeds the 5 MB limit.".into());
    }
    let session = get(session_id)?;
    let info = session.sftp.metadata(path).await.map_err(err)?;
    if info.is_dir() {
        return Err("Only regular files can be written.".into());
    }
    write_all(&session.sftp, path, content.as_bytes()).await
}

/// Reads `[start, end)` of a remote file.
pub async fn read_range(
    session_id: &str,
    path: &str,
    start: u64,
    end: u64,
) -> Result<Vec<u8>, String> {
    let session = get(session_id)?;
    let mut file = session.sftp.open(path).await.map_err(err)?;
    file.seek(std::io::SeekFrom::Start(start))
        .await
        .map_err(err)?;
    let expected = end.saturating_sub(start);
    let mut data = Vec::with_capacity(expected.min(64 << 20) as usize);
    (&mut file)
        .take(expected)
        .read_to_end(&mut data)
        .await
        .map_err(err)?;
    if data.len() as u64 != expected {
        return Err(format!(
            "Could not read the whole file: expected {expected} bytes, got {}.",
            data.len()
        ));
    }
    Ok(data)
}

// --- Transfers ---

async fn with_retry<T, F, Fut>(label: &str, mut run: F) -> Result<T, String>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T, String>>,
{
    let mut attempt = 0;
    loop {
        match run().await {
            Ok(value) => return Ok(value),
            Err(e) if attempt < TRANSFER_RETRIES => {
                let delay = RETRY_BASE_DELAY_MS * 2u64.pow(attempt);
                log::warn!(
                    "[sftp] {label} failed (attempt {}), retrying in {delay} ms: {e}",
                    attempt + 1
                );
                tokio::time::sleep(Duration::from_millis(delay)).await;
                attempt += 1;
            }
            Err(e) => return Err(e),
        }
    }
}

async fn put_once<P: Fn(u64, u64) + Sync>(
    sftp: &SftpSession,
    local: &Path,
    remote: &str,
    progress: &P,
) -> Result<(), String> {
    let mut source = tokio::fs::File::open(local)
        .await
        .map_err(|e| format!("Could not open {}: {e}", local.display()))?;
    let total = source.metadata().await.map_err(err)?.len();
    let mut target = sftp
        .open_with_flags(
            remote,
            OpenFlags::CREATE | OpenFlags::TRUNCATE | OpenFlags::WRITE,
        )
        .await
        .map_err(err)?;
    let mut buffer = vec![0u8; CHUNK];
    let mut sent = 0u64;
    progress(0, total);
    loop {
        let read = source.read(&mut buffer).await.map_err(err)?;
        if read == 0 {
            break;
        }
        target.write_all(&buffer[..read]).await.map_err(err)?;
        sent += read as u64;
        progress(sent, total.max(sent));
    }
    target.shutdown().await.map_err(err)
}

async fn get_once<P: Fn(u64, u64) + Sync>(
    sftp: &SftpSession,
    remote: &str,
    local: &Path,
    progress: &P,
) -> Result<(), String> {
    let total = sftp.metadata(remote).await.map_err(err)?.size.unwrap_or(0);
    let mut source = sftp.open(remote).await.map_err(err)?;
    let mut target = tokio::fs::File::create(local)
        .await
        .map_err(|e| format!("Could not write {}: {e}", local.display()))?;
    let mut buffer = vec![0u8; CHUNK];
    let mut received = 0u64;
    progress(0, total);
    loop {
        let read = source.read(&mut buffer).await.map_err(err)?;
        if read == 0 {
            break;
        }
        target.write_all(&buffer[..read]).await.map_err(err)?;
        received += read as u64;
        progress(received, total.max(received));
    }
    target.flush().await.map_err(err)?;
    target.sync_all().await.map_err(err)
}

/// Uploads to a remote `.part` and swaps it in only on success, so a failed
/// upload never replaces an existing file with a partial one.
async fn upload_atomic<P: Fn(u64, u64) + Sync>(
    sftp: &SftpSession,
    local: &Path,
    remote: &str,
    progress: &P,
) -> Result<(), String> {
    let temp = format!("{remote}.part");
    let result = async {
        with_retry(&format!("upload {remote}"), || {
            put_once(sftp, local, &temp, progress)
        })
        .await?;
        let _ = sftp.remove_file(remote).await;
        sftp.rename(&temp, remote).await.map_err(err)
    }
    .await;
    if result.is_err() {
        let _ = sftp.remove_file(&temp).await;
    }
    result
}

/// Downloads into a local `.part` renamed into place once complete, so an
/// interrupted transfer never leaves a truncated file that looks finished.
async fn download_atomic<P: Fn(u64, u64) + Sync>(
    sftp: &SftpSession,
    remote: &str,
    local: &Path,
    progress: &P,
) -> Result<(), String> {
    let mut temp = local.as_os_str().to_owned();
    temp.push(".part");
    let temp = PathBuf::from(temp);
    let result = async {
        with_retry(&format!("download {remote}"), || {
            get_once(sftp, remote, &temp, progress)
        })
        .await?;
        tokio::fs::rename(&temp, local).await.map_err(err)
    }
    .await;
    if result.is_err() {
        let _ = tokio::fs::remove_file(&temp).await;
    }
    result
}

pub async fn upload<P: Fn(u64, u64) + Sync>(
    session_id: &str,
    local: &Path,
    remote: &str,
    progress: &P,
) -> Result<(), String> {
    upload_atomic(&get(session_id)?.sftp, local, remote, progress).await
}

pub async fn download<P: Fn(u64, u64) + Sync>(
    session_id: &str,
    remote: &str,
    local: &Path,
    progress: &P,
) -> Result<(), String> {
    download_atomic(&get(session_id)?.sftp, remote, local, progress).await
}

/// Tracks byte and file counts while a folder is walked.
#[derive(Default)]
struct Tally {
    bytes: u64,
    discovered_bytes: u64,
    files: u64,
    discovered_files: u64,
}

pub async fn upload_entry<P: Fn(u64, u64, u64, u64) + Sync>(
    session_id: &str,
    local: &Path,
    remote: &str,
    progress: &P,
) -> Result<(), String> {
    let session = get(session_id)?;
    let tally = Mutex::new(Tally::default());
    progress(0, 0, 0, 0);
    upload_walk(&session.sftp, local, remote, &tally, progress).await?;
    let t = tally.lock().unwrap();
    progress(t.bytes, t.bytes, t.files, t.discovered_files);
    Ok(())
}

async fn upload_walk<P: Fn(u64, u64, u64, u64) + Sync>(
    sftp: &SftpSession,
    local: &Path,
    remote: &str,
    tally: &Mutex<Tally>,
    progress: &P,
) -> Result<(), String> {
    let meta = tokio::fs::symlink_metadata(local)
        .await
        .map_err(|e| format!("Could not read {}: {e}", local.display()))?;
    if !meta.is_dir() {
        let size = tokio::fs::metadata(local)
            .await
            .map(|m| m.len())
            .unwrap_or(meta.len());
        {
            let mut t = tally.lock().unwrap();
            t.discovered_bytes += size;
            t.discovered_files += 1;
        }
        let step = |sent: u64, _total: u64| {
            let t = tally.lock().unwrap();
            progress(
                t.bytes + sent,
                t.discovered_bytes.max(t.bytes + sent),
                t.files,
                t.discovered_files,
            );
        };
        upload_atomic(sftp, local, remote, &step).await?;
        let mut t = tally.lock().unwrap();
        t.bytes += size;
        t.files += 1;
        progress(
            t.bytes,
            t.discovered_bytes.max(t.bytes),
            t.files,
            t.discovered_files,
        );
        return Ok(());
    }
    mkdir_all(sftp, remote).await?;
    let mut children = tokio::fs::read_dir(local).await.map_err(err)?;
    while let Some(child) = children.next_entry().await.map_err(err)? {
        let name = child.file_name().to_string_lossy().into_owned();
        Box::pin(upload_walk(
            sftp,
            &child.path(),
            &join_remote(remote, &name),
            tally,
            progress,
        ))
        .await?;
    }
    Ok(())
}

pub async fn download_entry<P: Fn(u64, u64, u64, u64) + Sync>(
    session_id: &str,
    remote: &str,
    local: &Path,
    is_directory: bool,
    progress: &P,
) -> Result<(), String> {
    let session = get(session_id)?;
    let tally = Mutex::new(Tally::default());
    progress(0, 0, 0, 0);
    download_walk(&session.sftp, remote, local, is_directory, &tally, progress).await?;
    let t = tally.lock().unwrap();
    progress(t.bytes, t.bytes, t.files, t.discovered_files);
    Ok(())
}

async fn download_walk<P: Fn(u64, u64, u64, u64) + Sync>(
    sftp: &SftpSession,
    remote: &str,
    local: &Path,
    is_directory: bool,
    tally: &Mutex<Tally>,
    progress: &P,
) -> Result<(), String> {
    if !is_directory {
        if let Some(parent) = local.parent() {
            tokio::fs::create_dir_all(parent).await.map_err(err)?;
        }
        let size = sftp.metadata(remote).await.map_err(err)?.size.unwrap_or(0);
        {
            let mut t = tally.lock().unwrap();
            t.discovered_bytes += size;
            t.discovered_files += 1;
        }
        let step = |got: u64, _total: u64| {
            let t = tally.lock().unwrap();
            progress(
                t.bytes + got,
                t.discovered_bytes.max(t.bytes + got),
                t.files,
                t.discovered_files,
            );
        };
        download_atomic(sftp, remote, local, &step).await?;
        let mut t = tally.lock().unwrap();
        t.bytes += size;
        t.files += 1;
        progress(
            t.bytes,
            t.discovered_bytes.max(t.bytes),
            t.files,
            t.discovered_files,
        );
        return Ok(());
    }
    tokio::fs::create_dir_all(local).await.map_err(err)?;
    for item in read_dir(sftp, remote).await? {
        if item.attrs.is_symlink() {
            continue;
        }
        // Names come from the server; a crafted "../x" must not escape the folder.
        if !is_safe_segment(&item.name) {
            return Err(format!(
                "Unsafe name from the server, transfer stopped: {}",
                item.name
            ));
        }
        Box::pin(download_walk(
            sftp,
            &join_remote(remote, &item.name),
            &local.join(&item.name),
            item.attrs.is_dir(),
            tally,
            progress,
        ))
        .await?;
    }
    Ok(())
}

/// Adds an OpenSSH public key to the connected user's authorized_keys file.
pub async fn install_authorized_key(session_id: &str, public_key_line: &str) -> Result<(), String> {
    let session = get(session_id)?;
    let sftp = &session.sftp;
    let home = sftp.canonicalize(".").await.map_err(err)?;
    if !home.starts_with('/') {
        return Err("Could not find the user home folder on the server.".into());
    }
    let home = home.trim_end_matches('/');
    let ssh_dir = format!("{home}/.ssh");
    match sftp.symlink_metadata(&ssh_dir).await {
        Ok(meta) if meta.is_symlink() || !meta.is_dir() => {
            return Err("The ~/.ssh folder on the server is not a regular folder.".into())
        }
        Ok(_) => {}
        Err(_) => sftp.create_dir(&ssh_dir).await.map_err(err)?,
    }
    set_mode(sftp, &ssh_dir, 0o700).await?;
    let keys_path = format!("{ssh_dir}/authorized_keys");
    let existing = match sftp.symlink_metadata(&keys_path).await {
        Ok(meta) if meta.is_symlink() || meta.is_dir() => {
            return Err(
                "~/.ssh/authorized_keys must be a regular file, not a link or folder.".into(),
            )
        }
        Ok(meta) => {
            if meta.size.unwrap_or(0) > 2 * 1024 * 1024 {
                return Err(
                    "The file ~/.ssh/authorized_keys is too large to update safely.".into(),
                );
            }
            String::from_utf8_lossy(&read_all(sftp, &keys_path, 2 * 1024 * 1024).await?)
                .into_owned()
        }
        Err(_) => String::new(),
    };
    if !existing
        .lines()
        .any(|line| line.trim() == public_key_line.trim())
    {
        let separator = if !existing.is_empty() && !existing.ends_with('\n') {
            "\n"
        } else {
            ""
        };
        write_all(
            sftp,
            &keys_path,
            format!("{existing}{separator}{public_key_line}\n").as_bytes(),
        )
        .await?;
    }
    set_mode(sftp, &keys_path, 0o600).await
}

async fn set_mode(sftp: &SftpSession, path: &str, mode: u32) -> Result<(), String> {
    let attrs = FileAttributes {
        permissions: Some(mode),
        ..FileAttributes::empty()
    };
    sftp.set_metadata(path, attrs).await.map_err(err)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Connects to the first saved server of a profile copy and times each step.
    /// Run with VERSTA_TEST_PROFILE set; it only reads from the server.
    #[tokio::test]
    #[ignore]
    async fn live_connect() {
        let dir = PathBuf::from(std::env::var("VERSTA_TEST_PROFILE").unwrap());
        crate::secrets::init(&dir);
        store::init(dir).unwrap();
        let id = store::get_hosts()[0].id.clone();
        let host = store::get_host_with_secrets(&id).unwrap().unwrap();
        let t = std::time::Instant::now();
        let (mut handle, security) = open_ssh(&host).await.unwrap();
        eprintln!("handshake {:?} {:?}", t.elapsed(), security);
        authenticate(&mut handle, &host).await.unwrap();
        eprintln!("auth {:?}", t.elapsed());
        let channel = handle.channel_open_session().await.unwrap();
        eprintln!("channel {:?}", t.elapsed());
        channel.request_subsystem(true, "sftp").await.unwrap();
        eprintln!("subsystem {:?}", t.elapsed());
        let sftp = SftpSession::new(channel.into_stream()).await.unwrap();
        eprintln!("sftp {:?}", t.elapsed());
        let items = read_dir(&sftp, host.remote_path.as_deref().unwrap_or("/"))
            .await
            .unwrap();
        eprintln!("list {:?} items={}", t.elapsed(), items.len());
    }

    #[test]
    fn remote_paths() {
        assert_eq!(remote_dirname("/a/b.zip"), "/a");
        assert_eq!(remote_dirname("/a.zip"), "/");
        assert_eq!(remote_dirname("/a/b/"), "/a");
        assert_eq!(join_remote("/", "x"), "/x");
        assert_eq!(join_remote("/a", "x"), "/a/x");
        assert_eq!(permissions_string(0o100755), "rwxr-xr-x");
    }
}
