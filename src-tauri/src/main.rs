#![cfg_attr(windows, windows_subsystem = "windows")]

use std::process::Command;
use tauri::{Manager, PhysicalPosition, PhysicalSize, WebviewWindow};

#[cfg(windows)]
mod updates;

static TOOL_SESSION: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[tauri::command]
async fn launch(window: WebviewWindow, tool: String) -> Result<(), String> {
    let _session = TOOL_SESSION
        .try_lock()
        .map_err(|_| "Versta is busy. Try again shortly.")?;
    let name = match tool.as_str() {
        "sftp" => "versta-sftp",
        "terminal" => "versta-terminal",
        _ => return Err("Unknown application".into()),
    };
    let path = std::env::current_exe()
        .map_err(|err| err.to_string())?
        .with_file_name(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    window.hide().map_err(|err| err.to_string())?;
    let result = tauri::async_runtime::spawn_blocking(move || Command::new(path).spawn()?.wait())
        .await
        .map_err(|err| err.to_string())
        .and_then(|result| result.map_err(|err| err.to_string()));

    window.show().map_err(|err| err.to_string())?;
    let _ = window.set_focus();
    result.map(|_| ())
}

pub fn show_launcher(window: &WebviewWindow) -> tauri::Result<()> {
    if let Some(monitor) = window.current_monitor()?.or(window.primary_monitor()?) {
        let area = monitor.work_area();
        let scale = monitor.scale_factor();
        let inset = (24.0 * scale).round() as u32;
        let width = ((352.0 * scale).round() as u32).min(area.size.width.saturating_sub(inset));
        let height =
            ((416.0 * scale).round() as u32).min(area.size.height.saturating_sub(inset * 2));
        if width > 0 && height > 0 {
            window.set_size(PhysicalSize::new(width, height))?;
            let frame = window.outer_size()?;
            window.set_position(PhysicalPosition::new(
                area.position.x + area.size.width.saturating_sub(frame.width + inset) as i32,
                area.position.y + inset as i32,
            ))?;
        }
    }
    window.show()?;
    window.set_focus()
}

fn main() {
    let builder =
        tauri::Builder::default().plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                if window.is_visible().unwrap_or(false) {
                    let _ = window.unminimize();
                    let _ = window.set_focus();
                }
            }
        }));
    #[cfg(windows)]
    let builder = builder.plugin(tauri_plugin_updater::Builder::new().build());
    builder
        .setup(|app| {
            show_launcher(&app.get_webview_window("main").unwrap())?;
            #[cfg(windows)]
            updates::start(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![launch])
        .run(tauri::generate_context!())
        .expect("Failed to start Versta App");
}
