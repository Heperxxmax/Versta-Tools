//! File type detection, text decoding, and path validation for the file modules.

use base64::Engine;

fn ext_of(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    base.rfind('.')
        .map(|i| base[i + 1..].to_ascii_lowercase())
        .unwrap_or_default()
}

pub fn image_mime_type(name: &str) -> Option<&'static str> {
    Some(match ext_of(name).as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" | "jfif" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "svg" => "image/svg+xml",
        "avif" => "image/avif",
        "tif" | "tiff" => "image/tiff",
        "heic" => "image/heic",
        "heif" => "image/heif",
        "apng" => "image/apng",
        "jxl" => "image/jxl",
        _ => return None,
    })
}

pub fn is_image_name(name: &str) -> bool {
    image_mime_type(name).is_some()
}

pub fn video_mime_type(name: &str) -> Option<&'static str> {
    Some(match ext_of(name).as_str() {
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "ogv" | "ogg" => "video/ogg",
        "mkv" => "video/x-matroska",
        "avi" => "video/x-msvideo",
        "wmv" => "video/x-ms-wmv",
        "flv" => "video/x-flv",
        "mpg" | "mpeg" => "video/mpeg",
        "3gp" => "video/3gpp",
        "ts" | "m2ts" | "mts" => "video/mp2t",
        _ => return None,
    })
}

pub fn looks_binary(data: &[u8]) -> bool {
    data[..data.len().min(8000)].contains(&0)
}

/// UTF-8 with a leading BOM removed, invalid bytes replaced like Node does.
pub fn decode_text(data: &[u8]) -> String {
    let text = String::from_utf8_lossy(data);
    text.strip_prefix('\u{feff}').unwrap_or(&text).to_string()
}

pub fn data_url(mime: &str, data: &[u8]) -> String {
    format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(data)
    )
}

/// A single path element with no separators, traversal or drive prefix.
pub fn is_safe_segment(name: &str) -> bool {
    let bytes = name.as_bytes();
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', '\0'])
        && !(bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments() {
        for bad in [
            "",
            ".",
            "..",
            "../etc",
            "a/b",
            "a\\b",
            "/abs",
            "\\abs",
            "C:x",
            "C:\\Windows",
            "c:/x",
            "a\0b",
        ] {
            assert!(!is_safe_segment(bad), "{bad:?}");
        }
        for name in [
            "report.txt",
            "..hidden",
            "Отчёт 2024.pdf",
            "a.b.c",
            ".env",
            "no-ext",
        ] {
            assert!(is_safe_segment(name), "{name:?}");
        }
    }

    #[test]
    fn kinds() {
        assert_eq!(image_mime_type("/x/Photo.JPG"), Some("image/jpeg"));
        assert_eq!(video_mime_type("a.webm"), Some("video/webm"));
        assert!(looks_binary(b"a\0b"));
    }

    #[test]
    fn text_decoding_removes_only_the_leading_bom() {
        assert_eq!(decode_text(b"\xef\xbb\xbfhi"), "hi");
        assert_eq!(decode_text("привет 👋".as_bytes()), "привет 👋");
        assert_eq!(decode_text("a\u{feff}b".as_bytes()), "a\u{feff}b");
    }
}
