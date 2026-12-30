//! Streams image and video previews to the interface through the `versta-media`
//! protocol, with byte ranges so large videos are never loaded whole.

use crate::types::{now_ms, MediaPreviewUrl};
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::sync::{LazyLock, Mutex};
use tauri::http::{Request, Response, StatusCode};

pub const SCHEME: &str = "versta-media";
/// Largest slice sent for one range request; players ask for the rest as needed.
const MAX_RANGE_BYTES: u64 = 4 * 1024 * 1024;
/// A preview without a range (an image) is sent whole up to this size.
const MAX_WHOLE_BYTES: u64 = 256 * 1024 * 1024;
const LIFETIME_MS: i64 = 60 * 60 * 1000;

#[derive(Clone)]
pub enum Side {
    Local(String),
    Remote { session_id: String, path: String },
}

#[derive(Clone)]
struct Source {
    side: Side,
    mime_type: String,
    size: u64,
    expires_at: i64,
}

static SOURCES: LazyLock<Mutex<HashMap<String, Source>>> = LazyLock::new(Default::default);

/// The address the webview uses for a custom protocol differs per platform.
fn base_url() -> String {
    if cfg!(any(windows, target_os = "android")) {
        format!("http://{SCHEME}.localhost/")
    } else {
        format!("{SCHEME}://localhost/")
    }
}

pub fn create(side: Side, mime_type: &str, size: u64) -> MediaPreviewUrl {
    let mut sources = SOURCES.lock().unwrap();
    let now = now_ms();
    sources.retain(|_, s| s.expires_at > now);
    let token = uuid::Uuid::new_v4().to_string();
    sources.insert(
        token.clone(),
        Source {
            side,
            mime_type: mime_type.into(),
            size,
            expires_at: now + LIFETIME_MS,
        },
    );
    MediaPreviewUrl {
        url: format!("{}{token}", base_url()),
        mime_type: mime_type.into(),
        size,
    }
}

pub fn release(url: &str) {
    if let Some(token) = url.strip_prefix(&base_url()) {
        SOURCES.lock().unwrap().remove(token);
    }
}

fn status(code: StatusCode, size: u64) -> Response<Vec<u8>> {
    Response::builder()
        .status(code)
        .header("Content-Range", format!("bytes */{size}"))
        .body(Vec::new())
        .unwrap()
}

/// Parses `bytes=a-b`, `bytes=a-` or `bytes=-n` into `[start, end)`.
fn parse_range(header: &str, size: u64) -> Option<(u64, u64)> {
    let spec = header.strip_prefix("bytes=")?;
    let (a, b) = spec.split_once('-')?;
    let (start, end) = if a.is_empty() {
        let suffix: u64 = b.parse().ok().filter(|n| *n > 0)?;
        (size.saturating_sub(suffix), size)
    } else {
        let start: u64 = a.parse().ok()?;
        let end = if b.is_empty() {
            size
        } else {
            b.parse::<u64>().ok()?.saturating_add(1).min(size)
        };
        (start, end)
    };
    (start < size && end > start).then_some((start, end))
}

pub async fn handle(request: Request<Vec<u8>>) -> Response<Vec<u8>> {
    let token = request.uri().path().trim_start_matches('/').to_string();
    let source = {
        let mut sources = SOURCES.lock().unwrap();
        match sources.get(&token) {
            Some(s) if s.expires_at > now_ms() => Some(s.clone()),
            _ => {
                sources.remove(&token);
                None
            }
        }
    };
    let Some(source) = source else {
        return Response::builder()
            .status(StatusCode::NOT_FOUND)
            .body(b"Preview expired".to_vec())
            .unwrap();
    };
    let range = request
        .headers()
        .get("range")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let (start, end, partial) = match range {
        Some(header) => match parse_range(&header, source.size) {
            Some((start, end)) => (start, end.min(start + MAX_RANGE_BYTES), true),
            None => return status(StatusCode::RANGE_NOT_SATISFIABLE, source.size),
        },
        None if source.size > MAX_WHOLE_BYTES => (0, MAX_RANGE_BYTES.min(source.size), true),
        None => (0, source.size, false),
    };
    let mut builder = Response::builder()
        .status(if partial {
            StatusCode::PARTIAL_CONTENT
        } else {
            StatusCode::OK
        })
        .header("Accept-Ranges", "bytes")
        .header("Content-Type", &source.mime_type)
        .header("X-Content-Type-Options", "nosniff")
        .header("Cache-Control", "no-store")
        .header("Access-Control-Allow-Origin", "*");
    if partial {
        builder = builder.header(
            "Content-Range",
            format!("bytes {start}-{}/{}", end.saturating_sub(1), source.size),
        );
    }
    if request.method() == "HEAD" || source.size == 0 {
        return builder
            .header("Content-Length", (end - start).to_string())
            .body(Vec::new())
            .unwrap();
    }
    let data = match &source.side {
        Side::Local(path) => read_local(path.clone(), start, end).await,
        Side::Remote { session_id, path } => {
            crate::sftp::read_range(session_id, path, start, end).await
        }
    };
    match data {
        Ok(bytes) => builder.body(bytes).unwrap(),
        Err(err) => Response::builder()
            .status(StatusCode::INTERNAL_SERVER_ERROR)
            .body(err.into_bytes())
            .unwrap(),
    }
}

async fn read_local(path: String, start: u64, end: u64) -> Result<Vec<u8>, String> {
    tokio::task::spawn_blocking(move || {
        let mut file = std::fs::File::open(&path).map_err(|e| e.to_string())?;
        file.seek(SeekFrom::Start(start))
            .map_err(|e| e.to_string())?;
        let mut data = Vec::with_capacity((end - start) as usize);
        file.take(end - start)
            .read_to_end(&mut data)
            .map_err(|e| e.to_string())?;
        Ok(data)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::parse_range;

    #[test]
    fn ranges() {
        assert_eq!(parse_range("bytes=0-", 10), Some((0, 10)));
        assert_eq!(parse_range("bytes=2-4", 10), Some((2, 5)));
        assert_eq!(parse_range("bytes=-3", 10), Some((7, 10)));
        assert_eq!(parse_range("bytes=10-", 10), None);
        assert_eq!(parse_range("bytes=-0", 10), None);
        assert_eq!(parse_range("items=0-1", 10), None);
    }
}
