#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use connexio_rs::ui::app::ConnexioApp;

fn main() -> eframe::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Connexio — Rust")
            .with_inner_size([1360.0, 840.0])
            .with_min_inner_size([900.0, 600.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Connexio",
        options,
        Box::new(|cc| Ok(Box::new(ConnexioApp::new(cc)))),
    )
}
