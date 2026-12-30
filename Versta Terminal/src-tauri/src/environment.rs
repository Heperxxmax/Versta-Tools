use std::ffi::OsStr;
use std::path::{Path, PathBuf};

pub fn resolve(
    program: &OsStr,
    path: Option<&OsStr>,
    extensions: Option<&OsStr>,
) -> Option<PathBuf> {
    let program = Path::new(program);
    if program.is_absolute() || program.components().count() > 1 {
        return executable(program, extensions);
    }

    std::env::split_paths(path?)
        .filter(|directory| !directory.as_os_str().is_empty())
        .find_map(|directory| executable(&directory.join(program), extensions))
}

#[cfg(windows)]
fn executable(path: &Path, extensions: Option<&OsStr>) -> Option<PathBuf> {
    if path.extension().is_some() && path.is_file() {
        return Some(path.to_owned());
    }
    let extensions = extensions
        .and_then(OsStr::to_str)
        .unwrap_or(".COM;.EXE;.BAT;.CMD");
    extensions
        .split(';')
        .filter_map(|ext| {
            let ext = ext.strip_prefix('.')?;
            if ext.is_empty() || !ext.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
                return None;
            }
            let mut candidate = path.as_os_str().to_owned();
            candidate.push(".");
            candidate.push(ext);
            Some(PathBuf::from(candidate))
        })
        .find(|candidate| candidate.is_file())
}

#[cfg(not(windows))]
fn executable(path: &Path, _extensions: Option<&OsStr>) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let meta = path.metadata().ok()?;
    (meta.is_file() && meta.permissions().mode() & 0o111 != 0).then(|| path.to_owned())
}
