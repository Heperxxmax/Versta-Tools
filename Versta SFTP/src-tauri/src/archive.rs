//! Archive preview and extraction for ZIP, TAR, TGZ, and GZ files.
//! Every name is checked: no absolute paths, traversal, drive letters or links.

use crate::sftp::file_result;
use crate::types::{ArchiveEntry, ArchiveListing, FileReadResult};
use flate2::read::{DeflateDecoder, GzDecoder};
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

const MAX_ENTRIES: usize = 100_000;
const MAX_EXPANDED_BYTES: u64 = 20 * 1024 * 1024 * 1024;
const MAX_FILE_PREVIEW_BYTES: u64 = 5 * 1024 * 1024;
const S_IFMT: u32 = 0o170000;
const S_IFLNK: u32 = 0o120000;

#[derive(Clone, Copy, PartialEq)]
enum Format {
    Zip,
    Tar,
    Tgz,
    Gz,
}

fn format_of(name: &str) -> Result<Format, String> {
    let lower = name.to_lowercase();
    if lower.ends_with(".zip") {
        Ok(Format::Zip)
    } else if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        Ok(Format::Tgz)
    } else if lower.ends_with(".tar") {
        Ok(Format::Tar)
    } else if lower.ends_with(".gz") {
        Ok(Format::Gz)
    } else {
        Err("This archive format is not supported. ZIP, TAR, TGZ and GZ are.".into())
    }
}

fn format_label(format: Format) -> &'static str {
    match format {
        Format::Zip => "ZIP",
        Format::Tar => "TAR",
        Format::Tgz => "TGZ",
        Format::Gz => "GZ",
    }
}

pub fn archive_stem(name: &str) -> String {
    let lower = name.to_lowercase();
    for ext in [".tar.gz", ".tgz", ".zip", ".tar", ".gz"] {
        if lower.ends_with(ext) {
            let stem = &name[..name.len() - ext.len()];
            return if stem.is_empty() {
                "archive".into()
            } else {
                stem.to_string()
            };
        }
    }
    name.to_string()
}

fn base_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub fn safe_relative_path(input: &str) -> Result<String, String> {
    let unsafe_path = || format!("The archive contains an unsafe path: {input}");
    let normalized = input.replace('\\', "/");
    let bytes = normalized.as_bytes();
    if normalized.is_empty()
        || normalized.starts_with('/')
        || (bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
        || normalized.contains('\0')
    {
        return Err(unsafe_path());
    }
    let parts: Vec<&str> = normalized
        .split('/')
        .filter(|p| !p.is_empty() && *p != ".")
        .collect();
    if parts.is_empty() || parts.iter().any(|p| *p == ".." || p.contains(':')) {
        return Err(unsafe_path());
    }
    Ok(parts.join("/"))
}

fn ensure_limits(entries: &[ArchiveEntry]) -> Result<u64, String> {
    if entries.len() > MAX_ENTRIES {
        return Err(format!("The archive has more than {MAX_ENTRIES} files."));
    }
    let total: u64 = entries.iter().map(|e| e.size).sum();
    if total > MAX_EXPANDED_BYTES {
        return Err("The extracted archive would exceed the 20 GB safety limit.".into());
    }
    Ok(total)
}

fn open_zip(path: &Path) -> Result<zip::ZipArchive<BufReader<File>>, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    zip::ZipArchive::new(BufReader::new(file))
        .map_err(|_| "Could not open the ZIP archive.".to_string())
}

fn zip_entries(path: &Path) -> Result<Vec<ArchiveEntry>, String> {
    let mut zip = open_zip(path)?;
    if zip.len() > MAX_ENTRIES {
        return Err(format!("The archive has more than {MAX_ENTRIES} files."));
    }
    let mut entries = Vec::with_capacity(zip.len());
    for index in 0..zip.len() {
        let entry = zip.by_index_raw(index).map_err(|e| e.to_string())?;
        let name = entry.name().to_string();
        if entry.unix_mode().is_some_and(|m| m & S_IFMT == S_IFLNK) {
            return Err(format!(
                "Symbolic links in ZIP files are not supported: {name}"
            ));
        }
        entries.push(ArchiveEntry {
            path: safe_relative_path(&name)?,
            size: entry.size(),
            is_directory: name.ends_with('/'),
        });
    }
    ensure_limits(&entries)?;
    Ok(entries)
}

fn tar_reader(path: &Path, format: Format) -> Result<tar::Archive<Box<dyn Read>>, String> {
    let file = BufReader::new(File::open(path).map_err(|e| e.to_string())?);
    let reader: Box<dyn Read> = if format == Format::Tgz {
        Box::new(GzDecoder::new(file))
    } else {
        Box::new(file)
    };
    Ok(tar::Archive::new(reader))
}

fn tar_entries(path: &Path, format: Format) -> Result<Vec<ArchiveEntry>, String> {
    let mut archive = tar_reader(path, format)?;
    let mut entries = Vec::new();
    let mut invalid = Vec::new();
    for entry in archive.entries().map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| format!("The archive is damaged: {e}"))?;
        let raw = String::from_utf8_lossy(&entry.path_bytes()).into_owned();
        let kind = entry.header().entry_type();
        if kind.is_symlink() || kind.is_hard_link() {
            if invalid.len() < 5 {
                invalid.push(format!("{raw} (link)"));
            }
            continue;
        }
        if !(kind.is_file()
            || kind.is_dir()
            || kind == tar::EntryType::Continuous
            || kind == tar::EntryType::GNUSparse)
        {
            continue;
        }
        let Ok(relative) = safe_relative_path(&raw) else {
            if invalid.len() < 5 {
                invalid.push(raw);
            }
            continue;
        };
        if entries.len() >= MAX_ENTRIES {
            return Err(format!("The archive has more than {MAX_ENTRIES} files."));
        }
        entries.push(ArchiveEntry {
            path: relative,
            size: entry.size(),
            is_directory: kind.is_dir(),
        });
    }
    if !invalid.is_empty() {
        return Err(format!(
            "The archive contains unsafe paths or links: {}",
            invalid.join(", ")
        ));
    }
    ensure_limits(&entries)?;
    Ok(entries)
}

fn gz_output_name(path: &Path) -> String {
    let name = base_name(path);
    let stem = if name.to_lowercase().ends_with(".gz") {
        &name[..name.len() - 3]
    } else {
        &name
    };
    if stem.is_empty() {
        "extracted-file".into()
    } else {
        stem.to_string()
    }
}

pub async fn list_archive(path: PathBuf) -> Result<ArchiveListing, String> {
    tokio::task::spawn_blocking(move || {
        let format = format_of(&base_name(&path))?;
        let entries = match format {
            Format::Zip => zip_entries(&path)?,
            Format::Tar | Format::Tgz => tar_entries(&path, format)?,
            Format::Gz => vec![ArchiveEntry {
                path: gz_output_name(&path),
                size: 0,
                is_directory: false,
            }],
        };
        let total_size = ensure_limits(&entries)?;
        Ok(ArchiveListing {
            entries,
            total_size,
            format: format_label(format).into(),
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

fn read_limited(mut reader: impl Read) -> Result<Option<Vec<u8>>, String> {
    let mut data = Vec::new();
    reader
        .by_ref()
        .take(MAX_FILE_PREVIEW_BYTES + 1)
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    Ok(if data.len() as u64 > MAX_FILE_PREVIEW_BYTES {
        None
    } else {
        Some(data)
    })
}

fn archive_file_result(name: &str, data: Vec<u8>) -> FileReadResult {
    file_result(name, data.len() as u64, &data)
}

fn too_large(size: u64) -> FileReadResult {
    FileReadResult {
        kind: "too-large",
        size,
        ..Default::default()
    }
}

pub async fn read_archive_file(path: PathBuf, internal: String) -> Result<FileReadResult, String> {
    tokio::task::spawn_blocking(move || {
        let format = format_of(&base_name(&path))?;
        let requested = safe_relative_path(&internal)?;
        let not_found = || "The file was not found in the archive.".to_string();
        match format {
            Format::Zip => {
                let mut zip = open_zip(&path)?;
                for index in 0..zip.len() {
                    let entry = zip.by_index(index).map_err(|e| e.to_string())?;
                    let name = entry.name().replace('\\', "/");
                    if name.trim_end_matches('/') != requested {
                        continue;
                    }
                    if name.ends_with('/') {
                        return Err(not_found());
                    }
                    if entry.unix_mode().is_some_and(|m| m & S_IFMT == S_IFLNK) {
                        return Err("Symbolic links in an archive cannot be opened.".into());
                    }
                    if entry.size() > MAX_FILE_PREVIEW_BYTES {
                        return Ok(too_large(entry.size()));
                    }
                    let size = entry.size();
                    return Ok(match read_limited(entry)? {
                        Some(data) => archive_file_result(&requested, data),
                        None => too_large(size),
                    });
                }
                Err(not_found())
            }
            Format::Gz => {
                if requested != gz_output_name(&path) {
                    return Err(not_found());
                }
                let file = BufReader::new(File::open(&path).map_err(|e| e.to_string())?);
                Ok(match read_limited(GzDecoder::new(file))? {
                    Some(data) => archive_file_result(&requested, data),
                    None => too_large(0),
                })
            }
            Format::Tar | Format::Tgz => {
                // Validates every name first, like the listing does.
                tar_entries(&path, format)?;
                let mut archive = tar_reader(&path, format)?;
                for entry in archive.entries().map_err(|e| e.to_string())? {
                    let entry = entry.map_err(|e| e.to_string())?;
                    let raw = String::from_utf8_lossy(&entry.path_bytes()).into_owned();
                    if safe_relative_path(&raw).ok().as_deref() != Some(requested.as_str()) {
                        continue;
                    }
                    if entry.header().entry_type().is_dir() {
                        return Err(not_found());
                    }
                    if entry.size() > MAX_FILE_PREVIEW_BYTES {
                        return Ok(too_large(entry.size()));
                    }
                    let size = entry.size();
                    return Ok(match read_limited(entry)? {
                        Some(data) => archive_file_result(&requested, data),
                        None => too_large(size),
                    });
                }
                Err(not_found())
            }
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

fn target_inside(destination: &Path, relative: &str) -> Result<PathBuf, String> {
    let mut target = destination.to_path_buf();
    for part in relative.split('/') {
        target.push(part);
    }
    if !target.starts_with(destination) || target == destination {
        return Err(format!("Unsafe path in the archive: {relative}"));
    }
    Ok(target)
}

fn write_new(target: &Path, mut reader: impl Read) -> Result<(), String> {
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut out = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(target)
        .map_err(|e| e.to_string())?;
    std::io::copy(&mut reader, &mut out).map_err(|e| e.to_string())?;
    Ok(())
}

fn extract_blocking(path: &Path, destination: &Path) -> Result<(), String> {
    let format = format_of(&base_name(path))?;
    match format {
        Format::Zip => {
            zip_entries(path)?;
            let mut zip = open_zip(path)?;
            let mut total = 0u64;
            for index in 0..zip.len() {
                let entry = zip.by_index(index).map_err(|e| e.to_string())?;
                let name = entry.name().to_string();
                if entry.unix_mode().is_some_and(|m| m & S_IFMT == S_IFLNK) {
                    return Err(format!(
                        "Symbolic links in ZIP files are not supported: {name}"
                    ));
                }
                total += entry.size();
                if total > MAX_EXPANDED_BYTES {
                    return Err("The archive exceeds the extraction safety limit.".into());
                }
                let target = target_inside(destination, &safe_relative_path(&name)?)?;
                if name.ends_with('/') {
                    std::fs::create_dir_all(&target).map_err(|e| e.to_string())?;
                } else {
                    // Never write more than the directory promised (a zip bomb guard).
                    let size = entry.size();
                    write_new(&target, entry.take(size))?;
                }
            }
        }
        Format::Tar | Format::Tgz => {
            tar_entries(path, format)?;
            let mut archive = tar_reader(path, format)?;
            for entry in archive.entries().map_err(|e| e.to_string())? {
                let entry = entry.map_err(|e| e.to_string())?;
                let kind = entry.header().entry_type();
                let raw = String::from_utf8_lossy(&entry.path_bytes()).into_owned();
                if kind.is_symlink() || kind.is_hard_link() {
                    return Err(format!(
                        "The archive contains unsafe paths or links ({raw})."
                    ));
                }
                let target = target_inside(destination, &safe_relative_path(&raw)?)?;
                if kind.is_dir() {
                    std::fs::create_dir_all(&target).map_err(|e| e.to_string())?;
                } else if kind.is_file() || kind == tar::EntryType::Continuous {
                    write_new(&target, entry)?;
                }
            }
        }
        Format::Gz => {
            let file = BufReader::new(File::open(path).map_err(|e| e.to_string())?);
            let target = destination.join(gz_output_name(path));
            write_new(&target, GzDecoder::new(file).take(MAX_EXPANDED_BYTES))?;
        }
    }
    Ok(())
}

/// Extracts into `destination`, which must not exist yet; removed again on failure.
pub async fn extract_archive(path: PathBuf, destination: PathBuf) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        std::fs::create_dir(&destination).map_err(|e| e.to_string())?;
        let result = extract_blocking(&path, &destination);
        if result.is_err() {
            let _ = std::fs::remove_dir_all(&destination);
        }
        result
    })
    .await
    .map_err(|e| e.to_string())?
}

pub fn unique_local_extraction_path(archive: &Path) -> Result<PathBuf, String> {
    let parent = archive
        .parent()
        .ok_or("Could not choose a folder name for extraction.")?;
    let base = archive_stem(&base_name(archive));
    for index in 1..10_000 {
        let candidate = parent.join(if index == 1 {
            base.clone()
        } else {
            format!("{base} ({index})")
        });
        match std::fs::symlink_metadata(&candidate) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(candidate),
            Err(e) => return Err(e.to_string()),
            Ok(_) => continue,
        }
    }
    Err("Could not choose a folder name for extraction.".into())
}

// --- ZIP on the server, read by ranges so only the needed bytes travel ---

pub struct RemoteZipEntry {
    entry: ArchiveEntry,
    local_header_offset: u64,
    compressed_size: u64,
    compression_method: u16,
    flags: u16,
}

fn u16_at(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}

fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}

fn u64_at(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(b[o..o + 8].try_into().unwrap())
}

pub async fn remote_zip_directory<R, F>(size: u64, read: R) -> Result<Vec<RemoteZipEntry>, String>
where
    R: Fn(u64, u64) -> F,
    F: std::future::Future<Output = Result<Vec<u8>, String>>,
{
    let damaged = |what: &str| format!("The ZIP {what} is damaged.");
    let tail_start = size.saturating_sub(22 + 0xffff);
    let tail = read(tail_start, size).await?;
    let mut eocd = None;
    if tail.len() >= 22 {
        for offset in (0..=tail.len() - 22).rev() {
            if u32_at(&tail, offset) == 0x0605_4b50
                && offset + 22 + u16_at(&tail, offset + 20) as usize <= tail.len()
            {
                eocd = Some(offset);
                break;
            }
        }
    }
    let eocd = eocd.ok_or("Could not find the ZIP archive directory.")?;
    let mut count = u16_at(&tail, eocd + 10) as u64;
    let mut dir_size = u32_at(&tail, eocd + 12) as u64;
    let mut dir_offset = u32_at(&tail, eocd + 16) as u64;
    if count == 0xffff || dir_size == 0xffff_ffff || dir_offset == 0xffff_ffff {
        let eocd_abs = tail_start + eocd as u64;
        let locator = read(
            eocd_abs
                .checked_sub(20)
                .ok_or_else(|| damaged("directory locator"))?,
            eocd_abs,
        )
        .await?;
        if locator.len() < 20 || u32_at(&locator, 0) != 0x0706_4b50 {
            return Err("The ZIP64 directory locator is damaged.".into());
        }
        let zip64_offset = u64_at(&locator, 8);
        let zip64 = read(zip64_offset, zip64_offset + 56).await?;
        if zip64.len() < 56 || u32_at(&zip64, 0) != 0x0606_4b50 {
            return Err("The ZIP64 header is damaged.".into());
        }
        count = u64_at(&zip64, 32);
        dir_size = u64_at(&zip64, 40);
        dir_offset = u64_at(&zip64, 48);
    }
    if count as usize > MAX_ENTRIES {
        return Err(format!("The archive has more than {MAX_ENTRIES} files."));
    }
    if dir_size > 128 * 1024 * 1024
        || dir_offset
            .checked_add(dir_size)
            .is_none_or(|end| end > size)
    {
        return Err("The archive directory is too large or damaged.".into());
    }
    let buf = read(dir_offset, dir_offset + dir_size).await?;
    let mut entries = Vec::new();
    let mut cursor = 0usize;
    while cursor + 46 <= buf.len() && (entries.len() as u64) < count {
        if u32_at(&buf, cursor) != 0x0201_4b50 {
            return Err("The ZIP directory has a damaged entry.".into());
        }
        let flags = u16_at(&buf, cursor + 8);
        let method = u16_at(&buf, cursor + 10);
        let mut compressed = u32_at(&buf, cursor + 20) as u64;
        let mut uncompressed = u32_at(&buf, cursor + 24) as u64;
        let name_len = u16_at(&buf, cursor + 28) as usize;
        let extra_len = u16_at(&buf, cursor + 30) as usize;
        let comment_len = u16_at(&buf, cursor + 32) as usize;
        let external = u32_at(&buf, cursor + 38);
        let mut header_offset = u32_at(&buf, cursor + 42) as u64;
        let end = cursor + 46 + name_len + extra_len + comment_len;
        if end > buf.len() {
            return Err("The ZIP directory is truncated.".into());
        }
        let name_bytes = &buf[cursor + 46..cursor + 46 + name_len];
        let name = if flags & 0x0800 != 0 {
            String::from_utf8_lossy(name_bytes).into_owned()
        } else {
            name_bytes.iter().map(|&b| b as char).collect()
        };
        let mut extra = cursor + 46 + name_len;
        let extra_end = extra + extra_len;
        while extra + 4 <= extra_end {
            let id = u16_at(&buf, extra);
            let field_size = u16_at(&buf, extra + 2) as usize;
            let start = extra + 4;
            if start + field_size > extra_end {
                return Err("A ZIP extra field is damaged.".into());
            }
            if id == 0x0001 {
                let mut at = start;
                let mut next = |value: &mut u64| {
                    if *value == 0xffff_ffff && at + 8 <= start + field_size {
                        *value = u64_at(&buf, at);
                        at += 8;
                    }
                };
                next(&mut uncompressed);
                next(&mut compressed);
                next(&mut header_offset);
                break;
            }
            extra = start + field_size;
        }
        if (external >> 16) & S_IFMT == S_IFLNK {
            return Err(format!(
                "Symbolic links in ZIP files are not supported: {name}"
            ));
        }
        entries.push(RemoteZipEntry {
            entry: ArchiveEntry {
                path: safe_relative_path(&name)?,
                size: uncompressed,
                is_directory: name.ends_with('/'),
            },
            local_header_offset: header_offset,
            compressed_size: compressed,
            compression_method: method,
            flags,
        });
        cursor = end;
    }
    if entries.len() as u64 != count {
        return Err("Could not read every entry in the ZIP directory.".into());
    }
    let public: Vec<ArchiveEntry> = entries.iter().map(|e| e.entry.clone()).collect();
    ensure_limits(&public)?;
    Ok(entries)
}

pub async fn list_remote_zip<R, F>(size: u64, read: R) -> Result<ArchiveListing, String>
where
    R: Fn(u64, u64) -> F,
    F: std::future::Future<Output = Result<Vec<u8>, String>>,
{
    let entries: Vec<ArchiveEntry> = remote_zip_directory(size, read)
        .await?
        .into_iter()
        .map(|e| e.entry)
        .collect();
    let total_size = ensure_limits(&entries)?;
    Ok(ArchiveListing {
        entries,
        total_size,
        format: "ZIP".into(),
    })
}

pub async fn read_remote_zip_file<R, F>(
    size: u64,
    read: R,
    internal: &str,
) -> Result<FileReadResult, String>
where
    R: Fn(u64, u64) -> F,
    F: std::future::Future<Output = Result<Vec<u8>, String>>,
{
    let requested = safe_relative_path(internal)?;
    let entries = remote_zip_directory(size, &read).await?;
    let found = entries
        .into_iter()
        .find(|e| e.entry.path == requested && !e.entry.is_directory)
        .ok_or("The file was not found in the archive.")?;
    if found.entry.size > MAX_FILE_PREVIEW_BYTES {
        return Ok(too_large(found.entry.size));
    }
    if found.flags & 1 != 0 {
        return Err("Encrypted ZIP files cannot be previewed.".into());
    }
    let header = read(found.local_header_offset, found.local_header_offset + 30).await?;
    if header.len() < 30 || u32_at(&header, 0) != 0x0403_4b50 {
        return Err("A file header in the ZIP is damaged.".into());
    }
    let data_start =
        found.local_header_offset + 30 + u16_at(&header, 26) as u64 + u16_at(&header, 28) as u64;
    let compressed = read(data_start, data_start + found.compressed_size).await?;
    let data = match found.compression_method {
        0 => compressed,
        8 => {
            let mut out = Vec::new();
            DeflateDecoder::new(&compressed[..])
                .take(MAX_FILE_PREVIEW_BYTES + 1)
                .read_to_end(&mut out)
                .map_err(|_| "The file in the ZIP is damaged.".to_string())?;
            out
        }
        other => return Err(format!("Compression method {other} cannot be previewed.")),
    };
    if data.len() as u64 != found.entry.size {
        return Err("The extracted file size does not match the ZIP directory.".into());
    }
    Ok(archive_file_result(&requested, data))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn rejects_unsafe_paths() {
        for bad in [
            "/etc/passwd",
            "../x",
            "a/../../x",
            "C:/x",
            "a\\..\\b",
            "",
            "./",
            "a/b:c",
        ] {
            assert!(safe_relative_path(bad).is_err(), "{bad}");
        }
        assert_eq!(safe_relative_path("./a//b/").unwrap(), "a/b");
        assert_eq!(archive_stem("site.tar.gz"), "site");
    }

    fn sample_zip(dir: &Path) -> PathBuf {
        let path = dir.join("sample.zip");
        let mut writer = zip::ZipWriter::new(File::create(&path).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        writer.add_directory("docs/", options).unwrap();
        writer.start_file("docs/readme.txt", options).unwrap();
        writer.write_all(b"hello from zip").unwrap();
        writer.finish().unwrap();
        path
    }

    #[tokio::test]
    async fn zip_list_read_extract_and_ranges() {
        let dir = std::env::temp_dir().join(format!("versta-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let zip_path = sample_zip(&dir);

        let listing = list_archive(zip_path.clone()).await.unwrap();
        assert_eq!(listing.entries.len(), 2);
        let file = read_archive_file(zip_path.clone(), "docs/readme.txt".into())
            .await
            .unwrap();
        assert_eq!(file.text_content.as_deref(), Some("hello from zip"));

        let bytes = std::fs::read(&zip_path).unwrap();
        let read = |s: u64, e: u64| {
            let slice = bytes[s as usize..e as usize].to_vec();
            async move { Ok::<_, String>(slice) }
        };
        let remote = list_remote_zip(bytes.len() as u64, read).await.unwrap();
        assert_eq!(remote.entries.len(), 2);
        let remote_file = read_remote_zip_file(bytes.len() as u64, read, "docs/readme.txt")
            .await
            .unwrap();
        assert_eq!(remote_file.text_content.as_deref(), Some("hello from zip"));

        let target = unique_local_extraction_path(&zip_path).unwrap();
        extract_archive(zip_path.clone(), target.clone())
            .await
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(target.join("docs").join("readme.txt")).unwrap(),
            "hello from zip"
        );
        assert!(unique_local_extraction_path(&zip_path)
            .unwrap()
            .ends_with("sample (2)"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn tar_rejects_traversal() {
        let dir = std::env::temp_dir().join(format!("versta-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("bad.tar");
        // The tar crate refuses to write "..", so build the header by hand.
        let mut header = tar::Header::new_gnu();
        header.as_gnu_mut().unwrap().name[..7].copy_from_slice(b"../evil");
        header.set_size(1);
        header.set_entry_type(tar::EntryType::Regular);
        header.set_cksum();
        let mut builder = tar::Builder::new(File::create(&path).unwrap());
        builder.append(&header, &b"x"[..]).unwrap();
        builder.finish().unwrap();
        drop(builder);
        assert!(list_archive(path.clone()).await.is_err());
        assert!(extract_archive(path.clone(), dir.join("out"))
            .await
            .is_err());
        assert!(!dir.join("out").exists());
        assert!(!dir.parent().unwrap().join("evil").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
