mod app;
mod theme;

pub fn run() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("AoC Mod Manager")
            .with_app_id("aoc-mod-manager")
            .with_inner_size([1180.0, 740.0])
            .with_min_inner_size([820.0, 520.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native("AoC Mod Manager", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}
