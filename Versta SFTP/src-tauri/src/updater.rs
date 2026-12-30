//! Application updates from the GitHub releases feed. It reads the same
//! `latest.yml` the Electron build's electron-updater used, so one feed serves
//! both, and every installer is checked against its SHA-512 before it runs.

use crate::events;
use crate::types::UpdateState;
use base64::Engine;
use futures_util::StreamExt;
use sha2::{Digest, Sha512};
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;
use tokio::io::AsyncWriteExt;

static HTTP: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent(concat!("Versta/", env!("CARGO_PKG_VERSION")))
        .build()
        .expect("update HTTP client")
});

const FEED: &str = "https://github.com/Heperxxmax/versta-releases/releases";
/// Passive install with a progress bar, then the app starts again.
const INSTALL_ARGS: [&str; 3] = ["/P", "/R", "/UPDATE"];

struct Updater {
    state: UpdateState,
    busy: bool,
    installer: Option<PathBuf>,
}

static UPDATER: LazyLock<Mutex<Updater>> = LazyLock::new(|| {
    Mutex::new(Updater {
        state: UpdateState {
            status: if suite_managed() { "managed" } else { "idle" },
            current_version: current_version(),
            ..Default::default()
        },
        busy: false,
        installer: None,
    })
});
static TIMER: Mutex<Option<tauri::async_runtime::JoinHandle<()>>> = Mutex::new(None);

pub fn current_version() -> String {
    events::app()
        .map(|a| a.package_info().version.to_string())
        .unwrap_or_else(|| env!("CARGO_PKG_VERSION").into())
}

/// Updates only make sense for an installed build.
fn supported() -> bool {
    cfg!(windows) && !cfg!(debug_assertions)
}

fn suite_managed() -> bool {
    std::env::current_exe().is_ok_and(|exe| {
        exe.with_file_name(format!("versta-app{}", std::env::consts::EXE_SUFFIX)).is_file()
    })
}

pub fn state() -> UpdateState {
    UPDATER.lock().unwrap().state.clone()
}

fn publish(update: impl FnOnce(&mut UpdateState)) -> UpdateState {
    let state = {
        let mut updater = UPDATER.lock().unwrap();
        update(&mut updater.state);
        updater.state.current_version = current_version();
        updater.state.clone()
    };
    events::emit("updates:state", state.clone());
    state
}

struct Feed {
    version: String,
    file: String,
    sha512: String,
}

/// Reads the top-level `version`, `path` and `sha512` lines of latest.yml.
fn parse_feed(text: &str) -> Option<Feed> {
    let field = |name: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(&format!("{name}:")))
            .map(|v| v.trim().trim_matches(|c| c == '\'' || c == '"').to_string())
            .filter(|v| !v.is_empty())
    };
    Some(Feed {
        version: field("version")?,
        file: field("path")?,
        sha512: field("sha512")?,
    })
}

fn describe(error: &str) -> String {
    let lower = error.to_lowercase();
    if lower.contains("404") || lower.contains("not found") {
        "No updates have been published yet.".into()
    } else if lower.contains("401") || lower.contains("403") {
        "No access to the update server.".into()
    } else if lower.contains("connect")
        || lower.contains("dns")
        || lower.contains("timed out")
        || lower.contains("network")
    {
        "Could not connect. Check your internet connection and try again.".into()
    } else {
        "Could not check for updates. Try again later.".into()
    }
}

pub async fn check() -> UpdateState {
    if suite_managed() {
        return publish(|state| state.status = "managed");
    }
    if !supported() {
        return publish(|s| {
            s.status = "unsupported";
            s.error = None;
        });
    }
    {
        let mut updater = UPDATER.lock().unwrap();
        if updater.busy || updater.state.status == "downloaded" {
            return updater.state.clone();
        }
        updater.busy = true;
    }
    publish(|s| {
        s.status = "checking";
        s.error = None;
        s.percent = None;
    });
    let result = check_and_download().await;
    UPDATER.lock().unwrap().busy = false;
    match result {
        Ok(state) => state,
        Err(error) => publish(|s| {
            s.status = "error";
            s.error = Some(describe(&error));
        }),
    }
}

async fn check_and_download() -> Result<UpdateState, String> {
    let http = &*HTTP;
    let response = http
        .get(format!("{FEED}/latest/download/latest.yml"))
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(response.status().to_string());
    }
    let feed = parse_feed(&response.text().await.map_err(|e| e.to_string())?)
        .ok_or("The update feed is damaged.")?;
    let latest =
        semver::Version::parse(&feed.version).map_err(|_| "The update feed is damaged.")?;
    let current = semver::Version::parse(&current_version()).map_err(|e| e.to_string())?;
    if latest <= current {
        return Ok(publish(|s| {
            s.status = "up-to-date";
            s.version = None;
            s.percent = None;
            s.error = None;
        }));
    }
    if feed.file.contains(['/', '\\']) || !feed.file.to_lowercase().ends_with(".exe") {
        return Err("The update feed is damaged.".into());
    }
    publish(|s| {
        s.status = "available";
        s.version = Some(feed.version.clone());
        s.percent = Some(0);
    });

    let mut url = url::Url::parse(&format!("{FEED}/download/")).unwrap();
    url.path_segments_mut()
        .unwrap()
        .pop_if_empty()
        .push(&format!("v{}", feed.version))
        .push(&feed.file);
    let response = http
        .get(url)
        .timeout(Duration::from_secs(30 * 60))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(response.status().to_string());
    }
    let total = response.content_length().unwrap_or(0);
    let dir = std::env::temp_dir().join("versta-update");
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| e.to_string())?;
    let target = dir.join(&feed.file);
    let mut file = tokio::fs::File::create(&target)
        .await
        .map_err(|e| e.to_string())?;
    let mut hasher = Sha512::new();
    let mut received = 0u64;
    let mut last_percent = 0;
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| e.to_string())?;
        hasher.update(&chunk);
        file.write_all(&chunk).await.map_err(|e| e.to_string())?;
        received += chunk.len() as u64;
        let percent = (received * 100).checked_div(total).unwrap_or(0) as u32;
        if percent != last_percent {
            last_percent = percent;
            publish(|s| {
                s.status = "downloading";
                s.percent = Some(percent);
            });
        }
    }
    file.flush().await.map_err(|e| e.to_string())?;
    drop(file);
    let digest = base64::engine::general_purpose::STANDARD.encode(hasher.finalize());
    if digest != feed.sha512 {
        let _ = tokio::fs::remove_file(&target).await;
        return Err("The downloaded update is damaged.".into());
    }
    UPDATER.lock().unwrap().installer = Some(target);
    Ok(publish(|s| {
        s.status = "downloaded";
        s.version = Some(feed.version.clone());
        s.percent = Some(100);
        s.error = None;
    }))
}

/// Starts the downloaded installer and closes the app so it can replace it.
pub fn install(app: &tauri::AppHandle) -> Result<(), String> {
    if suite_managed() {
        return Err("Updates are managed by Versta App.".into());
    }
    let installer = UPDATER
        .lock()
        .unwrap()
        .installer
        .clone()
        .ok_or("No update has been downloaded yet.")?;
    std::process::Command::new(&installer)
        .args(INSTALL_ARGS)
        .spawn()
        .map_err(|e| format!("Could not start the installer: {e}"))?;
    app.exit(0);
    Ok(())
}

/// Checks shortly after start-up, then every six hours while the app is open.
pub fn schedule(enabled: bool) {
    let mut timer = TIMER.lock().unwrap();
    if let Some(handle) = timer.take() {
        handle.abort();
    }
    if suite_managed() {
        publish(|state| state.status = "managed");
        return;
    }
    if !supported() {
        publish(|s| s.status = "unsupported");
        return;
    }
    if !enabled {
        return;
    }
    *timer = Some(tauri::async_runtime::spawn(async {
        tokio::time::sleep(Duration::from_secs(8)).await;
        loop {
            check().await;
            tokio::time::sleep(Duration::from_secs(6 * 60 * 60)).await;
        }
    }));
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_electron_feed() {
        let text = "version: 0.2.0\nfiles:\n  - url: Versta-Setup-0.2.0.exe\n    sha512: abc==\n    size: 10\npath: Versta-Setup-0.2.0.exe\nsha512: abc==\nreleaseDate: '2026-11-11T00:00:00.000Z'\n";
        let feed = super::parse_feed(text).unwrap();
        assert_eq!(feed.version, "0.2.0");
        assert_eq!(feed.file, "Versta-Setup-0.2.0.exe");
        assert_eq!(feed.sha512, "abc==");
    }
}
