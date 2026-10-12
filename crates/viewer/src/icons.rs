//! Lucide SVG icons, recoloured to white once and tinted when drawn.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use egui::{Color32, Response, Sense, Ui, Vec2};

use crate::theme::Tokens;

macro_rules! icons {
    ($($name:literal),* $(,)?) => {
        &[$(($name, include_bytes!(concat!("../../../assets/icons/", $name, ".svg")))),*]
    };
}

static ICONS: &[(&str, &[u8])] = icons![
    "chevron-down",
    "chevron-right",
    "corner-down-right",
    "download",
    "eye",
    "eye-off",
    "file-image",
    "flip-horizontal",
    "flip-vertical",
    "folder",
    "folder-open",
    "layers",
    "lock",
    "moon",
    "plus",
    "rotate-ccw",
    "rotate-cw",
    "scan",
    "square",
    "square-dashed",
    "sun",
    "x",
    "zoom-in",
    "zoom-out",
];

fn white_icons() -> &'static HashMap<&'static str, Arc<[u8]>> {
    static MAP: OnceLock<HashMap<&'static str, Arc<[u8]>>> = OnceLock::new();
    MAP.get_or_init(|| {
        ICONS
            .iter()
            .map(|(name, bytes)| {
                let svg = String::from_utf8_lossy(bytes).replace("currentColor", "#ffffff").replace("stroke-width=\"2\"", "stroke-width=\"1.75\"");
                (*name, Arc::from(svg.into_bytes()))
            })
            .collect()
    })
}

pub fn image(name: &'static str, size: f32, tint: Color32) -> egui::Image<'static> {
    let bytes = white_icons().get(name).unwrap_or_else(|| panic!("unknown icon {name}")).clone();
    egui::Image::from_bytes(format!("bytes://icons/{name}.svg"), bytes).fit_to_exact_size(Vec2::splat(size)).tint(tint)
}

/// A square icon button. `selected` draws it in the accent state; a disabled
/// `Ui` dims it.
pub fn button(ui: &mut Ui, name: &'static str, box_size: f32, selected: bool, tooltip: &str) -> Response {
    let t = Tokens::get(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(box_size), Sense::click());
    let (bg, fg) = if !ui.is_enabled() {
        (Color32::TRANSPARENT, t.text_faint.gamma_multiply(0.6))
    } else if selected {
        (t.accent_soft, if t.dark { t.accent_text } else { t.accent })
    } else if response.is_pointer_button_down_on() {
        (t.pressed, t.text)
    } else if response.hovered() {
        (t.hover, t.text)
    } else {
        (Color32::TRANSPARENT, t.icon)
    };
    if ui.is_rect_visible(rect) {
        ui.painter().rect_filled(rect, t.radius_sm, bg);
        let glyph = (box_size * 0.56).round();
        image(name, glyph, fg).paint_at(ui, egui::Rect::from_center_size(rect.center(), Vec2::splat(glyph)));
    }
    response.on_hover_text(tooltip)
}
