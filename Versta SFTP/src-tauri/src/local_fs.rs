//! Local file browsing and file operations.

use crate::sftp::file_result;
use crate::types::{FileEntry, FileReadResult};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const MAX_PREVIEW_BYTES: u64 = 25 * 1024 * 1024;
const MAX_EDIT_BYTES: usize = 5 * 1024 * 1024;
const MAX_DIR_SCAN_ENTRIES: usize = 20_000;

/// Prefixes the error code Node used, which the interface turns into readable text.
pub fn io_err(e: std::io::Error) -> String {
    let code = match e.kind() {
        ErrorKind::PermissionDenied => "EPERM",
        ErrorKind::NotFound => "ENOENT",
        ErrorKind::AlreadyExists => "EEXIST",
        ErrorKind::NotADirectory => "ENOTDIR",
        ErrorKind::IsADirectory => "EISDIR",
        _ => return e.to_string(),
    };
    format!("{code}: {e}")
}

pub fn home() -> String {
    dirs::home_dir()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| "/".into())
}

pub fn drives() -> Vec<String> {
    if !cfg!(windows) {
        return vec!["/".into()];
    }
    (b'A'..=b'Z')
        .map(|c| format!("{}:\\", c as char))
        .filter(|d| Path::new(d).exists())
        .collect()
}

fn seconds(meta: &std::fs::Metadata) -> f64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

pub async fn list(dir: String) -> Result<Vec<FileEntry>, String> {
    tokio::task::spawn_blocking(move || list_blocking(&dir))
        .await
        .map_err(|e| e.to_string())?
}

fn list_blocking(dir: &str) -> Result<Vec<FileEntry>, String> {
    let reader = std::fs::read_dir(dir).map_err(|e| match e.kind() {
        ErrorKind::PermissionDenied => {
            format!("No access to the folder “{dir}”. Windows restricts reading it.")
        }
        ErrorKind::NotFound => format!("The folder “{dir}” no longer exists."),
        ErrorKind::NotADirectory => format!("The path “{dir}” is not a folder."),
        _ => format!("Could not read the folder “{dir}”."),
    })?;
    let mut entries = Vec::new();
    for item in reader.flatten() {
        if let Ok(entry) = file_entry(&item.path()) {
            entries.push(entry);
        }
    }
    Ok(entries)
}

pub fn file_entry(path: &Path) -> std::io::Result<FileEntry> {
    let link = std::fs::symlink_metadata(path)?;
    let is_link = link.file_type().is_symlink() || is_junction(&link);
    let meta = if is_link { std::fs::metadata(path)? } else { link };
    Ok(FileEntry {
        name: path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned(),
        path: path.to_string_lossy().into_owned(),
        is_directory: meta.is_dir(),
        is_symlink: is_link,
        size: if meta.is_dir() { 0 } else { meta.len() },
        modified_at: seconds(&meta),
        permissions: None,
    })
}

#[cfg(windows)]
fn is_junction(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_junction(_meta: &std::fs::Metadata) -> bool {
    false
}

/// Resolves junctions and links before the interface navigates into them.
pub fn resolve(path: &str) -> String {
    match std::fs::canonicalize(path) {
        Ok(resolved) => strip_verbatim(resolved),
        Err(_) => path.to_string(),
    }
}

/// `canonicalize` on Windows returns `\\?\C:\...`; the interface expects `C:\...`.
fn strip_verbatim(path: PathBuf) -> String {
    let text = path.to_string_lossy().into_owned();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        text
    }
}

pub async fn dir_size(dir: String) -> Result<u64, String> {
    tokio::task::spawn_blocking(move || {
        let (mut total, mut scanned) = (0u64, 0usize);
        let mut stack = vec![PathBuf::from(dir)];
        #[cfg(target_os = "macos")]
        let home = dirs::home_dir();
        while let Some(current) = stack.pop() {
            if scanned >= MAX_DIR_SCAN_ENTRIES {
                break;
            }
            // Check before opening the directory so a background scan does
            // not prompt for protected folders or external volumes.
            #[cfg(target_os = "macos")]
            if !home
                .as_deref()
                .is_some_and(|home| macos_size_path_allowed(&current, home))
            {
                return Err("Folder size is unavailable for protected locations.".into());
            }
            let Ok(reader) = std::fs::read_dir(&current) else {
                continue;
            };
            for item in reader.flatten() {
                if scanned >= MAX_DIR_SCAN_ENTRIES {
                    break;
                }
                scanned += 1;
                let Ok(kind) = item.file_type() else { continue };
                if kind.is_symlink() {
                    continue;
                }
                if kind.is_dir() {
                    stack.push(item.path());
                } else if let Ok(meta) = item.metadata() {
                    total += meta.len();
                }
            }
        }
        Ok(total)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(target_os = "macos")]
fn macos_size_path_allowed(path: &Path, home: &Path) -> bool {
    use std::path::Component;

    // macOS may expose the same location under either path.
    let data_volume = Path::new("/System/Volumes/Data");
    let Ok(path) = path.strip_prefix(data_volume).or_else(|_| path.strip_prefix("/")) else {
        return false;
    };
    let Ok(home) = home.strip_prefix(data_volume).or_else(|_| home.strip_prefix("/")) else {
        return false;
    };
    let mut relative = path.components();
    for parent_part in home.components() {
        if !relative.next().is_some_and(|part| {
            part.as_os_str().eq_ignore_ascii_case(parent_part.as_os_str())
        }) {
            return false;
        }
    }

    if relative.as_path().as_os_str().is_empty() {
        return false;
    }
    for (index, part) in relative.enumerate() {
        let Component::Normal(name) = part else {
            return false;
        };
        let name = name.to_string_lossy().to_ascii_lowercase();
        if index == 0
            && matches!(
                name.as_str(),
                "desktop" | "documents" | "downloads" | "library" | "movies" | "music" | "pictures"
            )
        {
            return false;
        }
        if [".musiclibrary", ".photoslibrary", ".photolibrary", ".imovielibrary", ".tvlibrary"]
            .iter()
            .any(|suffix| name.ends_with(suffix))
        {
            return false;
        }
    }
    true
}

#[cfg(all(test, target_os = "macos"))]
mod macos_size_tests {
    use super::*;

    #[test]
    fn limits_background_scans_to_unprotected_home_paths() {
        let home = Path::new("/Users/test");
        for path in ["/Users/test/Projects/source", "/System/Volumes/Data/Users/test/Projects"] {
            assert!(macos_size_path_allowed(Path::new(path), home), "{path}");
        }
        for path in [
            "/Users/test",
            "/Users/test/MuSiC",
            "/System/Volumes/Data/Users/test/Library/Mail",
            "/Users/test/Projects/Test.photoslibrary/originals",
            "/Users/test/Projects/../Documents",
            "/Volumes/Backup",
        ] {
            assert!(!macos_size_path_allowed(Path::new(path), home), "{path}");
        }
    }
}

pub fn mkdir(path: &str) -> Result<(), String> {
    std::fs::create_dir_all(path).map_err(io_err)
}

pub fn delete(path: &str) -> Result<(), String> {
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(io_err(e)),
        // A link or junction is removed itself, never the folder it points to.
        Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() && !is_junction(&meta) => {
            std::fs::remove_dir_all(path).map_err(io_err)
        }
        Ok(meta) if meta.is_dir() => std::fs::remove_dir(path).map_err(io_err),
        Ok(_) => std::fs::remove_file(path).map_err(io_err),
    }
}

pub fn rename(from: &str, to: &str) -> Result<(), String> {
    std::fs::rename(from, to).map_err(io_err)
}

pub fn copy_file(from: &str, to: &str) -> Result<(), String> {
    std::fs::copy(from, to).map(|_| ()).map_err(io_err)
}

pub async fn copy_entry(from: String, to: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || copy_tree(Path::new(&from), Path::new(&to)))
        .await
        .map_err(|e| e.to_string())?
}

fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    let meta = std::fs::metadata(from).map_err(io_err)?;
    if !meta.is_dir() {
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(io_err)?;
        }
        return std::fs::copy(from, to).map(|_| ()).map_err(io_err);
    }
    if to.starts_with(from) {
        return Err("A folder cannot be copied into itself.".into());
    }
    std::fs::create_dir_all(to).map_err(io_err)?;
    for item in std::fs::read_dir(from).map_err(io_err)? {
        let item = item.map_err(io_err)?;
        copy_tree(&item.path(), &to.join(item.file_name()))?;
    }
    Ok(())
}

pub fn create_file(path: &str) -> Result<(), String> {
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map(|_| ())
        .map_err(|e| {
            if e.kind() == ErrorKind::AlreadyExists {
                "A file with this name already exists.".to_string()
            } else {
                io_err(e)
            }
        })
}

pub async fn read_file(path: String) -> Result<FileReadResult, String> {
    tokio::task::spawn_blocking(move || {
        let meta = std::fs::metadata(&path).map_err(io_err)?;
        if !meta.is_file() {
            return Err("Preview is only available for files.".to_string());
        }
        if meta.len() > MAX_PREVIEW_BYTES {
            return Ok(FileReadResult {
                kind: "too-large",
                size: meta.len(),
                ..Default::default()
            });
        }
        let data = std::fs::read(&path).map_err(io_err)?;
        Ok(file_result(&path, meta.len(), &data))
    })
    .await
    .map_err(|e| e.to_string())?
}

pub fn write_file(path: &str, content: &str) -> Result<(), String> {
    if content.len() > MAX_EDIT_BYTES {
        return Err("The edited file exceeds the 5 MB limit.".into());
    }
    let meta = std::fs::metadata(path).map_err(io_err)?;
    if !meta.is_file() {
        return Err("Only regular files can be written.".into());
    }
    std::fs::write(path, content).map_err(io_err)
}
