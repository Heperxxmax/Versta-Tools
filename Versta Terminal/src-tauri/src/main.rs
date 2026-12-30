#![cfg_attr(windows, windows_subsystem = "windows")]

mod appearance;
mod backdrop;
mod desktop;
mod environment;
mod horizon;
mod preferences;
mod profiles;
mod session;
mod settings_ui;
mod shell_integration;
mod ssh;
#[cfg(windows)]
mod window_controls;

use eframe::egui::ViewportBuilder;

fn main() {
    let viewport = ViewportBuilder::default()
        .with_title("Versta Terminal")
        .with_inner_size([1120.0, 720.0])
        .with_min_inner_size([620.0, 395.0])
        .with_decorations(!cfg!(windows))
        .with_transparent(true);
    #[cfg(target_os = "macos")]
    let viewport = viewport
        .with_fullsize_content_view(true)
        .with_titlebar_shown(false)
        .with_title_shown(false);
    #[cfg(any(windows, target_os = "macos"))]
    let icon_bytes = include_bytes!("../icons/desktop-icon.png");
    #[cfg(not(any(windows, target_os = "macos")))]
    let icon_bytes = include_bytes!("../icons/icon.png");
    let viewport = match eframe::icon_data::from_png_bytes(icon_bytes) {
        Ok(icon) => viewport.with_icon(icon),
        Err(_) => viewport,
    };

    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    if let Err(error) = eframe::run_native(
        "Versta Terminal",
        options,
        Box::new(|cc| {
            #[cfg(windows)]
            cc.egui_ctx
                .send_viewport_cmd(eframe::egui::ViewportCommand::SetTheme(
                    eframe::egui::SystemTheme::Dark,
                ));
            #[cfg(windows)]
            let _ = window_vibrancy::apply_acrylic(cc, Some((12, 12, 12, 32)));
            Ok(Box::new(desktop::Desktop::new(
                &cc.egui_ctx,
                cc.gl.as_deref(),
            )))
        }),
    ) {
        rfd::MessageDialog::new()
            .set_title("Versta Terminal")
            .set_level(rfd::MessageLevel::Error)
            .set_description(format!("Could not open Versta Terminal.\n\n{error}"))
            .show();
        std::process::exit(1);
    }
}
