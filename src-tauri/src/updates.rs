use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tauri_plugin_updater::UpdaterExt;
use winreg::{enums::HKEY_CURRENT_USER, RegKey};

const CHECK_INTERVAL: Duration = Duration::from_secs(60 * 60);
const RETRY_INTERVAL: Duration = Duration::from_secs(5 * 60);
const ACTIVE_RECHECK: Duration = Duration::from_secs(5);
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const TOOLS: [&str; 3] = ["versta-terminal.exe", "versta-sftp.exe", "versta.exe"];

pub fn start(app: AppHandle) {
    let (Some(endpoint), Some(public_key)) = (
        option_env!("VERSTA_UPDATE_ENDPOINT").filter(|value| !value.is_empty()),
        option_env!("VERSTA_UPDATE_PUBLIC_KEY").filter(|value| !value.is_empty()),
    ) else {
        return;
    };
    // The NSIS update targets the registered installation. Leave portable copies alone.
    if !registered_installation() {
        return;
    }

    tauri::async_runtime::spawn(async move {
        loop {
            let result = check(&app, endpoint, public_key).await;
            let _ = app.emit("suite-update-status", "");
            if let Err(error) = &result {
                eprintln!("Versta update: {error}");
            }
            tokio::time::sleep(if result.is_ok() {
                CHECK_INTERVAL
            } else {
                RETRY_INTERVAL
            })
            .await;
        }
    });
}

fn registered_installation() -> bool {
    let Ok(executable) = std::env::current_exe().and_then(std::fs::canonicalize) else {
        return false;
    };
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"SoftwareMicrosoftWindowsCurrentVersionUninstallVersta App");
    let Ok(folder) = key.and_then(|key| key.get_value::<String, _>("InstallLocation")) else {
        return false;
    };
    let folder = PathBuf::from(folder.trim_matches('"'));
    folder.join("uninstall.exe").is_file()
        && folder
            .join("versta-app.exe")
            .canonicalize()
            .is_ok_and(|path| path == executable)
}

async fn check(
    app: &AppHandle,
    endpoint: &str,
    public_key: &str,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let updater = app
        .updater_builder()
        .pubkey(public_key)
        .endpoints(vec![endpoint.parse()?])?
        .timeout(Duration::from_secs(120))
        .build()?;
    let Some(update) = updater.check().await? else {
        return Ok(());
    };

    let _ = app.emit("suite-update-status", "Downloading Versta update…");
    let package = update.download(|_, _| {}, || {}).await?;
    let _ = app.emit(
        "suite-update-status",
        "Update ready. Waiting for Versta tools to close…",
    );

    loop {
        if let Ok(_session) = crate::TOOL_SESSION.try_lock() {
            // Also check tools opened from outside the launcher.
            if tauri::async_runtime::spawn_blocking(tools_are_closed).await?? {
                let _ = app.emit("suite-update-status", "Installing Versta update…");
                return Ok(update.install(package)?);
            }
        }
        tokio::time::sleep(ACTIVE_RECHECK).await;
    }
}

fn tools_are_closed() -> std::io::Result<bool> {
    let system = std::env::var_os("SystemRoot").ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::NotFound, "SystemRoot is missing")
    })?;
    let output = Command::new(PathBuf::from(system).join("System32/tasklist.exe"))
        .args(["/FO", "CSV", "/NH"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()?;
    if !output.status.success() {
        return Err(std::io::Error::other(
            "Could not check running Versta tools",
        ));
    }
    Ok(!String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| line.strip_prefix('"')?.split('"').next())
        .any(|image| TOOLS.iter().any(|tool| image.eq_ignore_ascii_case(tool))))
}
