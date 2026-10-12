//! Graphical viewer for Procreate documents, built on egui.

mod app;
mod canvas;
mod icons;
mod jobs;
mod menu;
mod panels;
mod theme;
mod widgets;

use std::path::PathBuf;

pub const APP_ID: &str = "io.github.jkwill87.procreate-toolbox";

/// Opens the viewer window, blocking until it is closed.
pub fn run(files: Vec<PathBuf>) -> anyhow::Result<()> {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/app-icon/icon-256.png")).ok();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Procreate Toolbox")
        .with_app_id(APP_ID)
        .with_inner_size([1280.0, 820.0])
        .with_min_inner_size([640.0, 420.0])
        .with_drag_and_drop(true);
    if let Some(icon) = icon {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions { viewport, centered: true, ..Default::default() };
    eframe::run_native(
        "Procreate Toolbox",
        options,
        Box::new(move |cc| {
            let app = app::ViewerApp::new(cc, files);
            #[cfg(target_os = "macos")]
            let app = app.with_native_menu(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| anyhow::anyhow!("could not start the viewer: {e}"))
}
