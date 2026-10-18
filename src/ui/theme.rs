use eframe::egui::{self, Color32, CornerRadius, Stroke, Visuals};

pub const ACCENT: Color32 = Color32::from_rgb(0x9b, 0x6b, 0xff);
pub const ACCENT_DIM: Color32 = Color32::from_rgb(0x4c, 0x36, 0x80);
pub const OK: Color32 = Color32::from_rgb(0x5f, 0xd3, 0x8d);
pub const WARN: Color32 = Color32::from_rgb(0xf2, 0xc1, 0x4e);
pub const ERR: Color32 = Color32::from_rgb(0xf2, 0x5f, 0x6b);
/// Sheikah-slate blue for headings.
pub const SHEIKAH: Color32 = Color32::from_rgb(0x4f, 0xc3, 0xf7);

pub fn apply(ctx: &egui::Context, dark: bool) {
    let mut v = if dark { Visuals::dark() } else { Visuals::light() };
    let radius = CornerRadius::same(6);
    if dark {
        v.panel_fill = Color32::from_rgb(0x17, 0x16, 0x1d);
        v.window_fill = Color32::from_rgb(0x1e, 0x1c, 0x26);
        v.extreme_bg_color = Color32::from_rgb(0x10, 0x0f, 0x14);
        v.faint_bg_color = Color32::from_rgb(0x21, 0x1f, 0x2a);
        v.widgets.noninteractive.bg_fill = Color32::from_rgb(0x1e, 0x1c, 0x26);
        v.widgets.inactive.bg_fill = Color32::from_rgb(0x2a, 0x27, 0x36);
        v.widgets.inactive.weak_bg_fill = Color32::from_rgb(0x2a, 0x27, 0x36);
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x38, 0x33, 0x4a);
        v.widgets.active.weak_bg_fill = ACCENT_DIM;
        v.selection.bg_fill = ACCENT_DIM;
    } else {
        v.selection.bg_fill = Color32::from_rgb(0xd9, 0xcc, 0xff);
    }
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.hyperlink_color = if dark { SHEIKAH } else { Color32::from_rgb(0x1a, 0x6f, 0xa8) };
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = radius;
    }
    v.window_corner_radius = CornerRadius::same(10);
    let theme = if dark { egui::Theme::Dark } else { egui::Theme::Light };
    ctx.set_theme(theme);
    ctx.set_visuals_of(theme, v);

    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
    });
}

fn pick(ui: &egui::Ui, dark: Color32, light: Color32) -> Color32 {
    if ui.visuals().dark_mode { dark } else { light }
}

pub fn ok(ui: &egui::Ui) -> Color32 {
    pick(ui, OK, Color32::from_rgb(0x1f, 0x8a, 0x4c))
}

pub fn warn(ui: &egui::Ui) -> Color32 {
    pick(ui, WARN, Color32::from_rgb(0xa8, 0x6a, 0x00))
}

pub fn err(ui: &egui::Ui) -> Color32 {
    pick(ui, ERR, Color32::from_rgb(0xc0, 0x26, 0x36))
}

pub fn heading(ui: &egui::Ui) -> Color32 {
    pick(ui, SHEIKAH, Color32::from_rgb(0x1a, 0x6f, 0xa8))
}
