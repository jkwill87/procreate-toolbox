//! The document view: a composited image split into GPU textures, with zoom
//! about the pointer, panning, 90° view rotation and flips.

use egui::{Color32, Mesh, Pos2, Rect, Sense, Shape, TextureHandle, TextureOptions, Ui, Vec2, pos2, vec2};
use image::RgbaImage;

use crate::theme::Tokens;
use crate::widgets;

const MIN_ZOOM: f32 = 0.01;
const MAX_ZOOM: f32 = 64.0;
const FIT_MARGIN: f32 = 48.0;
const STEP: f32 = 1.25;

/// View transform. `zoom` is device pixels per image pixel, so 1.0 is 100%.
#[derive(Debug, Clone, Copy)]
pub struct ViewState {
    pub zoom: f32,
    /// Image-space point shown at the centre of the canvas.
    pub center: Vec2,
    pub quarter_turns: u8,
    pub flip_h: bool,
    pub flip_v: bool,
    pub fit_pending: bool,
    /// Last canvas rect and scale factor, for toolbar actions between frames.
    last_rect: Rect,
    last_ppp: f32,
}

impl Default for ViewState {
    fn default() -> Self {
        Self { zoom: 1.0, center: Vec2::ZERO, quarter_turns: 0, flip_h: false, flip_v: false, fit_pending: true, last_rect: Rect::NOTHING, last_ppp: 1.0 }
    }
}

impl ViewState {
    fn scale(&self, ppp: f32) -> f32 {
        self.zoom / ppp
    }

    /// Image space to screen-relative offset (before scaling), honouring flips then rotation.
    fn map_vec(&self, mut v: Vec2) -> Vec2 {
        if self.flip_h {
            v.x = -v.x;
        }
        if self.flip_v {
            v.y = -v.y;
        }
        for _ in 0..self.quarter_turns % 4 {
            v = vec2(-v.y, v.x);
        }
        v
    }

    fn unmap_vec(&self, mut v: Vec2) -> Vec2 {
        for _ in 0..self.quarter_turns % 4 {
            v = vec2(v.y, -v.x);
        }
        if self.flip_v {
            v.y = -v.y;
        }
        if self.flip_h {
            v.x = -v.x;
        }
        v
    }

    fn image_to_screen(&self, rect: Rect, ppp: f32, p: Vec2) -> Pos2 {
        rect.center() + self.map_vec(p - self.center) * self.scale(ppp)
    }

    fn screen_to_image(&self, rect: Rect, ppp: f32, p: Pos2) -> Vec2 {
        self.center + self.unmap_vec((p - rect.center()) / self.scale(ppp))
    }

    fn zoom_about(&mut self, rect: Rect, ppp: f32, anchor: Pos2, zoom: f32) {
        let before = self.screen_to_image(rect, ppp, anchor);
        self.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self.center = before - self.unmap_vec((anchor - rect.center()) / self.scale(ppp));
    }

    fn fit(&mut self, rect: Rect, ppp: f32, size: [u32; 2]) {
        let (w, h) = if self.quarter_turns % 2 == 1 { (size[1], size[0]) } else { (size[0], size[1]) };
        let points = ((rect.width() - FIT_MARGIN) / w as f32).min((rect.height() - FIT_MARGIN) / h as f32).clamp(0.0001, 1.0);
        self.zoom = (points * ppp).clamp(MIN_ZOOM, MAX_ZOOM);
        self.center = vec2(size[0] as f32 / 2.0, size[1] as f32 / 2.0);
        self.fit_pending = false;
    }

    pub fn zoom_in(&mut self) {
        self.step_zoom(STEP);
    }

    pub fn zoom_out(&mut self) {
        self.step_zoom(1.0 / STEP);
    }

    fn step_zoom(&mut self, factor: f32) {
        let rect = self.last_rect;
        self.zoom_about(rect, self.last_ppp, rect.center(), self.zoom * factor);
    }

    pub fn actual_size(&mut self) {
        let rect = self.last_rect;
        self.zoom_about(rect, self.last_ppp, rect.center(), 1.0);
    }

    pub fn rotate(&mut self, clockwise: bool) {
        self.quarter_turns = (self.quarter_turns + if clockwise { 1 } else { 3 }) % 4;
    }
}

/// A composited image uploaded as one or more textures, each at most
/// `max_texture_side` (capped at 4096) on a side.
pub struct CanvasImage {
    pub size: [u32; 2],
    blocks: Vec<(Rect, TextureHandle)>,
}

impl CanvasImage {
    pub fn upload(ctx: &egui::Context, name: &str, img: &RgbaImage) -> Self {
        let block = ctx.input(|i| i.max_texture_side).min(4096) as u32;
        let options = TextureOptions {
            magnification: egui::TextureFilter::Nearest,
            minification: egui::TextureFilter::Linear,
            wrap_mode: egui::TextureWrapMode::ClampToEdge,
            mipmap_mode: Some(egui::TextureFilter::Linear),
        };
        let mut blocks = Vec::new();
        for y in (0..img.height()).step_by(block as usize) {
            for x in (0..img.width()).step_by(block as usize) {
                let (w, h) = (block.min(img.width() - x), block.min(img.height() - y));
                let sub = image::imageops::crop_imm(img, x, y, w, h).to_image();
                let color = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], sub.as_raw());
                let texture = ctx.load_texture(format!("{name}-{x}-{y}"), color, options);
                blocks.push((Rect::from_min_size(pos2(x as f32, y as f32), vec2(w as f32, h as f32)), texture));
            }
        }
        Self { size: [img.width(), img.height()], blocks }
    }
}

pub fn show(ui: &mut Ui, view: &mut ViewState, image: &CanvasImage) -> egui::Response {
    let t = Tokens::get(ui.ctx());
    let rect = ui.available_rect_before_wrap();
    let response = ui.allocate_rect(rect, Sense::click_and_drag());
    let ppp = ui.ctx().pixels_per_point();
    view.last_rect = rect;
    view.last_ppp = ppp;
    if view.fit_pending {
        view.fit(rect, ppp, image.size);
    }

    handle_input(ui, &response, view, rect, ppp, image.size);

    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, t.canvas);

    let corners = [vec2(0.0, 0.0), vec2(image.size[0] as f32, 0.0), vec2(image.size[0] as f32, image.size[1] as f32), vec2(0.0, image.size[1] as f32)];
    let screen = corners.map(|c| view.image_to_screen(rect, ppp, c));
    let bounds = Rect::from_points(&screen);
    painter.add(egui::Shadow { offset: [0, 4], blur: 18, spread: 0, color: t.shadow }.as_shape(bounds, 0));
    widgets::checker(&painter, bounds.intersect(rect), 8.0, &t);

    for (block, texture) in &image.blocks {
        let pts = [block.left_top(), block.right_top(), block.right_bottom(), block.left_bottom()].map(|p| view.image_to_screen(rect, ppp, p.to_vec2()));
        if !Rect::from_points(&pts).intersects(rect) {
            continue;
        }
        let mut mesh = Mesh::with_texture(texture.id());
        for (p, uv) in pts.iter().zip([pos2(0.0, 0.0), pos2(1.0, 0.0), pos2(1.0, 1.0), pos2(0.0, 1.0)]) {
            mesh.vertices.push(egui::epaint::Vertex { pos: *p, uv, color: Color32::WHITE });
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        painter.add(Shape::mesh(mesh));
    }
    response
}

fn handle_input(ui: &Ui, response: &egui::Response, view: &mut ViewState, rect: Rect, ppp: f32, size: [u32; 2]) {
    if response.double_clicked() {
        view.fit(rect, ppp, size);
        return;
    }
    if response.dragged_by(egui::PointerButton::Primary) || response.dragged_by(egui::PointerButton::Middle) {
        view.center -= view.unmap_vec(response.drag_delta()) / view.scale(ppp);
    }
    if !response.hovered() {
        return;
    }
    let (scroll, zoom_delta, pointer) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta(), i.pointer.hover_pos()));
    if zoom_delta != 1.0 {
        view.zoom_about(rect, ppp, pointer.unwrap_or(rect.center()), view.zoom * zoom_delta);
    } else if scroll != Vec2::ZERO {
        view.center -= view.unmap_vec(scroll) / view.scale(ppp);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mapping_round_trips_for_every_orientation() {
        let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(800.0, 600.0));
        for turns in 0..4 {
            for (flip_h, flip_v) in [(false, false), (true, false), (false, true), (true, true)] {
                let view = ViewState { zoom: 1.5, center: vec2(100.0, 50.0), quarter_turns: turns, flip_h, flip_v, ..Default::default() };
                let p = vec2(37.0, 81.0);
                let back = view.screen_to_image(rect, 2.0, view.image_to_screen(rect, 2.0, p));
                assert!((back - p).length() < 1e-3, "turns={turns} flip=({flip_h},{flip_v})");
            }
        }
    }

    #[test]
    fn zoom_keeps_anchor_fixed() {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
        let mut view = ViewState { center: vec2(400.0, 300.0), quarter_turns: 1, ..Default::default() };
        let anchor = pos2(123.0, 456.0);
        let before = view.screen_to_image(rect, 1.0, anchor);
        view.zoom_about(rect, 1.0, anchor, 3.0);
        assert!((view.screen_to_image(rect, 1.0, anchor) - before).length() < 1e-3);
    }

    #[test]
    fn fit_respects_rotation() {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(1048.0, 548.0));
        let mut view = ViewState { quarter_turns: 1, ..Default::default() };
        view.fit(rect, 1.0, [2000, 1000]);
        // Rotated, the 1000px side runs across and the 2000px side runs down.
        assert!((view.zoom - 0.25).abs() < 1e-4);
    }
}
