#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod gui;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("ProUtils")
            .with_inner_size([1250.0, 800.0])
            .with_min_inner_size([820.0, 520.0]),
        ..Default::default()
    };
    eframe::run_native("ProUtils", options, Box::new(|cc| Ok(Box::new(gui::App::new(cc)))))
}
