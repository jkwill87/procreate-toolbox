use egui::{Color32, Rect, Ui, Vec2};

use crate::theme::{self, Tokens};

/// Small all-caps-free section heading in the faint text colour.
pub fn section_label(ui: &mut Ui, text: &str) {
    let t = Tokens::get(ui.ctx());
    ui.label(egui::RichText::new(text).font(theme::medium(11.5)).color(t.text_faint));
}

pub fn vline(ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(Vec2::new(1.0, 16.0), egui::Sense::hover());
    ui.painter().vline(rect.center().x, rect.y_range(), egui::Stroke::new(1.0, t.separator));
}

/// Paints a checkerboard behind transparent content.
pub fn checker(painter: &egui::Painter, rect: Rect, cell: f32, t: &Tokens) {
    painter.rect_filled(rect, 0.0, t.checker_light);
    let cols = (rect.width() / cell).ceil() as i32;
    let rows = (rect.height() / cell).ceil() as i32;
    for y in 0..rows {
        for x in (y % 2..cols).step_by(2) {
            let min = rect.min + Vec2::new(x as f32 * cell, y as f32 * cell);
            let cell_rect = Rect::from_min_size(min, Vec2::splat(cell)).intersect(rect);
            painter.rect_filled(cell_rect, 0.0, t.checker_dark);
        }
    }
}

pub fn color32(rgba: [f32; 4]) -> Color32 {
    let [r, g, b, a] = rgba.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// Key/value row for the info panel.
pub fn property_row(ui: &mut Ui, key: &str, value: impl Into<egui::WidgetText>) {
    let t = Tokens::get(ui.ctx());
    ui.label(egui::RichText::new(key).color(t.text_dim));
    ui.add(egui::Label::new(value).truncate());
    ui.end_row();
}
