use std::collections::{HashMap, HashSet};

use egui::{Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Panel, RichText, Sense, Stroke, TextureHandle, Ui, Vec2, vec2};
use procreate::export::Format;
use procreate::{BlendMode, Node};

use crate::app::{Action, DocView, TabState, ViewerApp};
use crate::canvas;
use crate::icons;
use crate::theme::{self, ThemeChoice, Tokens};
use crate::widgets;

const ICON_BOX: f32 = 28.0;

fn shortcut_label(key: &str) -> String {
    if cfg!(target_os = "macos") { format!("⌘{key}") } else { format!("Ctrl+{key}") }
}

pub fn show(ui: &mut Ui, app: &mut ViewerApp, actions: &mut Vec<Action>) {
    #[cfg(not(target_os = "macos"))]
    crate::menu::bar(ui, app, actions);
    toolbar(ui, app, actions);
    if !app.tabs.is_empty() {
        tab_strip(ui, app, actions);
    }
    status_bar(ui, app);
    if app.prefs.show_dock
        && let Some(view) = app.active_view_mut()
    {
        dock(ui, view);
    }
    central(ui, app, actions);
    drop_overlay(ui.ctx());
    toasts(ui.ctx(), app);
}

fn toolbar(ui: &mut Ui, app: &mut ViewerApp, actions: &mut Vec<Action>) {
    let t = Tokens::get(ui.ctx());
    Panel::top("toolbar").exact_size(40.0).frame(Frame::NONE.fill(t.chrome).inner_margin(Margin::symmetric(8, 0))).show(ui, |ui| {
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if icons::button(ui, "folder-open", ICON_BOX, false, &format!("Open ({})", shortcut_label("O"))).clicked() {
                actions.push(Action::Open);
            }
            let last_format = app.prefs.export_format;
            let view = app.active_view_mut();
            let has_doc = view.is_some();
            ui.add_enabled_ui(has_doc, |ui| {
                let tooltip = format!("Export as PNG, JPEG or PSD ({} repeats the last format)", shortcut_label("E"));
                let response = icons::button(ui, "download", ICON_BOX, false, &tooltip);
                egui::Popup::menu(&response).show(|ui| {
                    for format in Format::ALL {
                        if ui.selectable_label(format == last_format, format.label()).clicked() {
                            actions.push(Action::ExportAs(format));
                        }
                    }
                });
            });
            ui.add_space(6.0);
            widgets::vline(ui);
            ui.add_space(6.0);

            let mut fallback = canvas::ViewState::default();
            let v = match view {
                Some(view) => &mut view.view,
                None => &mut fallback,
            };
            ui.add_enabled_ui(has_doc, |ui| {
                if icons::button(ui, "zoom-out", ICON_BOX, false, "Zoom out (-)").clicked() {
                    v.zoom_out();
                }
                let zoom = if has_doc { format!("{:.0}%", v.zoom * 100.0) } else { String::new() };
                ui.add_sized([52.0, ICON_BOX], egui::Label::new(RichText::new(zoom).font(FontId::monospace(12.0)).color(t.text_dim)));
                if icons::button(ui, "zoom-in", ICON_BOX, false, "Zoom in (+)").clicked() {
                    v.zoom_in();
                }
                if icons::button(ui, "scan", ICON_BOX, false, "Fit to window (0, or double-click)").clicked() {
                    v.fit_pending = true;
                }
                if icons::button(ui, "square", ICON_BOX, false, "Actual pixels (1)").clicked() {
                    v.actual_size();
                }
                ui.add_space(6.0);
                widgets::vline(ui);
                ui.add_space(6.0);
                if icons::button(ui, "rotate-ccw", ICON_BOX, false, "Rotate view left (Shift+R)").clicked() {
                    v.rotate(false);
                }
                if icons::button(ui, "rotate-cw", ICON_BOX, false, "Rotate view right (R)").clicked() {
                    v.rotate(true);
                }
                if icons::button(ui, "flip-horizontal", ICON_BOX, v.flip_h, "Flip view horizontally (H)").clicked() {
                    v.flip_h = !v.flip_h;
                }
                if icons::button(ui, "flip-vertical", ICON_BOX, v.flip_v, "Flip view vertically (V)").clicked() {
                    v.flip_v = !v.flip_v;
                }
            });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icons::button(ui, "layers", ICON_BOX, app.prefs.show_dock, "Show layers and info").clicked() {
                    actions.push(Action::ToggleDock);
                }
                let theme_icon = match app.prefs.theme {
                    ThemeChoice::System if ui.ctx().theme() == egui::Theme::Dark => "moon",
                    ThemeChoice::System => "sun",
                    ThemeChoice::Dark => "moon",
                    ThemeChoice::Light => "sun",
                };
                if icons::button(ui, theme_icon, ICON_BOX, false, &format!("Theme: {} (click to change)", app.prefs.theme.label())).clicked() {
                    actions.push(Action::ToggleTheme);
                }
            });
        });
    });
}

fn tab_strip(ui: &mut Ui, app: &mut ViewerApp, actions: &mut Vec<Action>) {
    let t = Tokens::get(ui.ctx());
    Panel::top("tabs").exact_size(30.0).frame(Frame::NONE.fill(t.dock).inner_margin(Margin { left: 6, right: 6, top: 4, bottom: 0 })).show(ui, |ui| {
        egui::ScrollArea::horizontal().scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (i, tab) in app.tabs.iter().enumerate() {
                    let selected = app.active == Some(i);
                    let font = theme::medium(12.0);
                    let mut job = egui::text::LayoutJob::simple_singleline(tab.title.clone(), font, if selected { t.text } else { t.text_dim });
                    job.wrap = egui::text::TextWrapping::truncate_at_width(196.0);
                    let galley = ui.painter().layout_job(job);
                    let width = (galley.size().x + 44.0).clamp(90.0, 240.0);
                    let (rect, response) = ui.allocate_exact_size(vec2(width, 26.0), Sense::click());
                    let close_rect = egui::Rect::from_center_size(rect.right_center() - vec2(14.0, 0.0), Vec2::splat(18.0));
                    let close = ui.interact(close_rect, response.id.with("close"), Sense::click());
                    let bg = if selected {
                        t.chrome
                    } else if response.hovered() {
                        t.hover
                    } else {
                        Color32::TRANSPARENT
                    };
                    ui.painter().rect_filled(rect, CornerRadius { nw: t.radius as u8, ne: t.radius as u8, sw: 0, se: 0 }, bg);
                    let text_rect = rect.shrink2(vec2(10.0, 0.0));
                    ui.painter().with_clip_rect(text_rect.with_max_x(close_rect.left() - 4.0)).galley(
                        text_rect.left_center() - vec2(0.0, galley.size().y / 2.0),
                        galley,
                        t.text,
                    );
                    if close.hovered() {
                        ui.painter().rect_filled(close_rect, t.radius_sm, t.pressed);
                    }
                    if selected || response.hovered() || close.hovered() {
                        icons::image("x", 12.0, t.icon).paint_at(ui, egui::Rect::from_center_size(close_rect.center(), Vec2::splat(12.0)));
                    }
                    let response = response.on_hover_text(tab.path.display().to_string());
                    if close.clicked() || response.middle_clicked() {
                        actions.push(Action::CloseTab(i));
                    } else if response.clicked() {
                        actions.push(Action::SelectTab(i));
                    }
                }
                if icons::button(ui, "plus", 24.0, false, "Open another file").clicked() {
                    actions.push(Action::Open);
                }
            });
        });
    });
}

fn status_bar(ui: &mut Ui, app: &mut ViewerApp) {
    let t = Tokens::get(ui.ctx());
    Panel::bottom("status").exact_size(24.0).frame(Frame::NONE.fill(t.chrome).inner_margin(Margin::symmetric(10, 0))).show(ui, |ui| {
        ui.horizontal_centered(|ui| {
            let dim = |s: String| RichText::new(s).size(11.5).color(t.text_dim);
            match app.active_tab().map(|tab| &tab.state) {
                Some(TabState::Ready(view)) => {
                    let m = &view.doc.meta;
                    let (w, h) = m.oriented_size();
                    let mut layer_count = 0;
                    procreate::for_each_layer(&view.doc.layers, &mut |_| layer_count += 1);
                    ui.label(RichText::new(format!("{:.0}%", view.view.zoom * 100.0)).font(FontId::monospace(11.0)).color(t.text_dim));
                    widgets::vline(ui);
                    ui.label(dim(format!("{w} × {h} px")));
                    widgets::vline(ui);
                    ui.label(dim(format!("{layer_count} layer{}", if layer_count == 1 { "" } else { "s" })));
                    if let Some(name) = m.color_profile.as_ref().and_then(|p| p.name.clone()) {
                        widgets::vline(ui);
                        ui.label(dim(name));
                    }
                    if view.is_rendering() {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add(egui::Spinner::new().size(12.0));
                            ui.label(dim("Rendering".into()));
                        });
                    }
                }
                Some(TabState::Loading) => {
                    ui.add(egui::Spinner::new().size(12.0));
                    ui.label(dim("Loading".into()));
                }
                Some(TabState::Failed(_)) => {
                    ui.label(RichText::new("Could not open file").size(11.5).color(t.danger));
                }
                None => {
                    ui.label(dim(format!("Open a .procreate file with {} or drop one here", shortcut_label("O"))));
                }
            }
        });
    });
}

fn central(ui: &mut Ui, app: &mut ViewerApp, actions: &mut Vec<Action>) {
    let t = Tokens::get(ui.ctx());
    egui::CentralPanel::no_frame().frame(Frame::NONE.fill(t.canvas)).show(ui, |ui| {
        let Some(index) = app.active else {
            empty_state(ui, actions);
            return;
        };
        match &mut app.tabs[index].state {
            TabState::Ready(view) => {
                canvas::show(ui, &mut view.view, &view.image);
            }
            TabState::Loading => {
                ui.centered_and_justified(|ui| ui.add(egui::Spinner::new().size(28.0)));
            }
            TabState::Failed(err) => {
                let err = err.clone();
                ui.vertical_centered(|ui| {
                    ui.add_space(ui.available_height() / 3.0);
                    ui.add(icons::image("file-image", 48.0, t.text_faint));
                    ui.add_space(8.0);
                    ui.label(RichText::new("This file couldn't be opened").font(theme::semibold(15.0)));
                    ui.label(RichText::new(err).color(t.text_dim));
                });
            }
        }
    });
}

fn empty_state(ui: &mut Ui, actions: &mut Vec<Action>) {
    let t = Tokens::get(ui.ctx());
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() / 2.0 - 90.0).max(20.0));
        ui.add(icons::image("file-image", 56.0, t.text_faint));
        ui.add_space(12.0);
        ui.label(RichText::new("No document open").font(theme::semibold(16.0)));
        ui.label(RichText::new("Drop a .procreate file here, or open one to view, inspect and export it.").color(t.text_dim));
        ui.add_space(12.0);
        let button = egui::Button::new(RichText::new("Open…").color(t.accent_text)).fill(t.accent).min_size(vec2(96.0, 28.0));
        if ui.add(button).clicked() {
            actions.push(Action::Open);
        }
    });
}

fn drop_overlay(ctx: &egui::Context) {
    if ctx.input(|i| i.raw.hovered_files.is_empty()) {
        return;
    }
    let t = Tokens::get(ctx);
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("drop-overlay")));
    let rect = ctx.content_rect();
    painter.rect_filled(rect, 0.0, Color32::from_black_alpha(120));
    painter.rect_stroke(rect.shrink(12.0), t.radius_lg, Stroke::new(2.0, t.accent), egui::StrokeKind::Inside);
    painter.text(rect.center(), Align2::CENTER_CENTER, "Drop to open", theme::semibold(20.0), Color32::WHITE);
}

fn toasts(ctx: &egui::Context, app: &ViewerApp) {
    if app.toasts.is_empty() {
        return;
    }
    let t = Tokens::get(ctx);
    egui::Area::new(egui::Id::new("toasts")).anchor(Align2::RIGHT_BOTTOM, vec2(-16.0, -36.0)).order(egui::Order::Tooltip).show(ctx, |ui| {
        for toast in &app.toasts {
            Frame::NONE
                .fill(t.card)
                .stroke(Stroke::new(1.0, if toast.error { t.danger } else { t.card_border }))
                .corner_radius(t.radius)
                .inner_margin(Margin::symmetric(12, 8))
                .shadow(egui::Shadow { offset: [0, 4], blur: 16, spread: 0, color: t.shadow })
                .show(ui, |ui| {
                    ui.set_max_width(420.0);
                    ui.label(RichText::new(&toast.text).color(if toast.error { t.danger } else { t.text }));
                });
            ui.add_space(6.0);
        }
    });
}

fn dock(ui: &mut Ui, view: &mut DocView) {
    let t = Tokens::get(ui.ctx());
    Panel::right("dock").resizable(true).default_size(300.0).size_range(240.0..=520.0).frame(Frame::NONE.fill(t.dock).inner_margin(Margin::same(8))).show(
        ui,
        |ui| {
            let mut changed = false;
            Panel::bottom("properties").frame(Frame::NONE.inner_margin(Margin { left: 0, right: 0, top: 8, bottom: 0 })).show(ui, |ui| {
                changed |= properties(ui, view);
                ui.add_space(4.0);
                egui::CollapsingHeader::new(RichText::new("Document").font(theme::semibold(12.5)))
                    .id_salt("info")
                    .default_open(false)
                    .show(ui, |ui| info(ui, view));
            });

            ui.horizontal(|ui| {
                ui.add(icons::image("layers", 14.0, t.text_dim));
                ui.label(RichText::new("Layers").font(theme::semibold(12.5)));
            });
            ui.add_space(2.0);
            let DocView { doc, thumbnails, selected, collapsed, .. } = view;
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                let mut rows = RowCtx { thumbnails, selected, collapsed, changed: &mut changed };
                node_rows(ui, &mut doc.layers, &mut Vec::new(), 0, &mut rows);
                background_row(ui, doc, &mut changed);
            });
            if changed {
                view.dirty = true;
            }
        },
    );
}

struct RowCtx<'a> {
    thumbnails: &'a HashMap<String, TextureHandle>,
    selected: &'a mut Option<Vec<usize>>,
    collapsed: &'a mut HashSet<Vec<usize>>,
    changed: &'a mut bool,
}

fn node_rows(ui: &mut Ui, nodes: &mut [Node], path: &mut Vec<usize>, depth: usize, ctx: &mut RowCtx) {
    for (i, node) in nodes.iter_mut().enumerate() {
        path.push(i);
        let is_selected = ctx.selected.as_deref() == Some(path.as_slice());
        match node {
            Node::Group(group) => {
                let is_collapsed = ctx.collapsed.contains(path);
                let subtitle = format!("{} · {:.0}%", group.blend.name(), group.opacity * 100.0);
                let r = row(ui, path, depth, RowKind::Group { collapsed: is_collapsed }, group.display_name(), &subtitle, !group.hidden, is_selected);
                if r.toggle_visibility {
                    group.hidden = !group.hidden;
                    *ctx.changed = true;
                }
                if r.toggle_collapse && !ctx.collapsed.remove(path) {
                    ctx.collapsed.insert(path.clone());
                }
                if r.select {
                    *ctx.selected = Some(path.clone());
                }
                if !ctx.collapsed.contains(path) {
                    node_rows(ui, &mut group.children, path, depth + 1, ctx);
                }
            }
            Node::Layer(layer) => {
                let subtitle = format!("{} · {:.0}%", layer.blend.name(), layer.opacity * 100.0);
                let kind =
                    RowKind::Layer { thumbnail: ctx.thumbnails.get(&layer.uuid), clipped: layer.clipped, mask: layer.mask.is_some(), locked: layer.locked };
                let r = row(ui, path, depth, kind, layer.display_name(), &subtitle, !layer.hidden, is_selected);
                if r.toggle_visibility {
                    layer.hidden = !layer.hidden;
                    *ctx.changed = true;
                }
                if r.select {
                    *ctx.selected = Some(path.clone());
                }
            }
        }
        path.pop();
    }
}

enum RowKind<'a> {
    Group { collapsed: bool },
    Layer { thumbnail: Option<&'a TextureHandle>, clipped: bool, mask: bool, locked: bool },
}

#[derive(Default)]
struct RowResult {
    select: bool,
    toggle_visibility: bool,
    toggle_collapse: bool,
}

#[allow(clippy::too_many_arguments)]
fn row(ui: &mut Ui, path: &[usize], depth: usize, kind: RowKind, name: &str, subtitle: &str, visible: bool, selected: bool) -> RowResult {
    let t = Tokens::get(ui.ctx());
    let height = if matches!(kind, RowKind::Layer { .. }) { 44.0 } else { 34.0 };
    let id = ui.make_persistent_id(("layer-row", path));
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let eye_rect = egui::Rect::from_center_size(rect.right_center() - vec2(18.0, 0.0), Vec2::splat(24.0));
    let eye = ui.interact(eye_rect, id.with("eye"), Sense::click());
    let mut result = RowResult { select: response.clicked(), toggle_visibility: eye.clicked(), ..Default::default() };
    if !ui.is_rect_visible(rect) {
        return result;
    }

    let painter = ui.painter_at(rect);
    let bg = if selected {
        t.row_selected
    } else if response.hovered() {
        t.hover
    } else {
        t.card
    };
    painter.rect_filled(rect, t.radius_sm, bg);
    let mut x = rect.left() + 6.0 + depth as f32 * 14.0;
    let alpha = if visible { 1.0 } else { 0.45 };

    match kind {
        RowKind::Group { collapsed } => {
            let chevron_rect = egui::Rect::from_center_size(egui::pos2(x + 8.0, rect.center().y), Vec2::splat(18.0));
            let chevron = ui.interact(chevron_rect, id.with("chevron"), Sense::click());
            result.toggle_collapse = chevron.clicked() || response.double_clicked();
            icons::image(if collapsed { "chevron-right" } else { "chevron-down" }, 14.0, t.icon)
                .paint_at(ui, egui::Rect::from_center_size(chevron_rect.center(), Vec2::splat(14.0)));
            x += 20.0;
            icons::image("folder", 16.0, t.icon.gamma_multiply(alpha))
                .paint_at(ui, egui::Rect::from_min_size(egui::pos2(x, rect.center().y - 8.0), Vec2::splat(16.0)));
            x += 24.0;
        }
        RowKind::Layer { thumbnail, clipped, mask, locked } => {
            if clipped {
                icons::image("corner-down-right", 12.0, t.text_dim)
                    .paint_at(ui, egui::Rect::from_min_size(egui::pos2(x, rect.center().y - 6.0), Vec2::splat(12.0)));
                x += 14.0;
            }
            let thumb_box = egui::Rect::from_min_size(egui::pos2(x, rect.center().y - 17.0), Vec2::splat(34.0));
            if let Some(tex) = thumbnail {
                let size = tex.size_vec2();
                let fit = (size * (34.0 / size.x.max(size.y))).max(Vec2::splat(1.0));
                let img_rect = egui::Rect::from_center_size(thumb_box.center(), fit);
                widgets::checker(&painter, img_rect, 4.0, &t);
                painter.image(tex.id(), img_rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(alpha));
                painter.rect_stroke(img_rect, 0.0, Stroke::new(1.0, t.card_border), egui::StrokeKind::Outside);
            }
            x += 42.0;
            let mut badge_x = eye_rect.left() - 4.0;
            for (on, icon) in [(locked, "lock"), (mask, "square-dashed")] {
                if on {
                    badge_x -= 16.0;
                    icons::image(icon, 12.0, t.text_faint)
                        .paint_at(ui, egui::Rect::from_min_size(egui::pos2(badge_x, rect.center().y - 6.0), Vec2::splat(12.0)));
                }
            }
        }
    }

    let text_right = eye_rect.left() - 40.0;
    let text_clip = rect.with_min_x(x).with_max_x(text_right.max(x + 20.0));
    let name_color = if visible { t.text } else { t.text_faint };
    painter.with_clip_rect(text_clip).text(egui::pos2(x, rect.center().y - 1.0), Align2::LEFT_BOTTOM, name, theme::medium(12.5), name_color);
    painter.with_clip_rect(text_clip).text(egui::pos2(x, rect.center().y + 1.0), Align2::LEFT_TOP, subtitle, FontId::proportional(11.0), t.text_faint);

    if eye.hovered() {
        painter.rect_filled(eye_rect, t.radius_sm, t.pressed);
    }
    icons::image(if visible { "eye" } else { "eye-off" }, 15.0, if visible { t.icon } else { t.text_faint })
        .paint_at(ui, egui::Rect::from_center_size(eye_rect.center(), Vec2::splat(15.0)));
    eye.on_hover_text(if visible { "Hide" } else { "Show" });
    result
}

fn background_row(ui: &mut Ui, doc: &mut procreate::Document, changed: &mut bool) {
    let t = Tokens::get(ui.ctx());
    ui.add_space(2.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    let eye_rect = egui::Rect::from_center_size(rect.right_center() - vec2(18.0, 0.0), Vec2::splat(24.0));
    let eye = ui.interact(eye_rect, egui::Id::new("background-eye"), Sense::click());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, t.radius_sm, t.card);
    let visible = !doc.meta.background_hidden;
    let swatch = egui::Rect::from_min_size(egui::pos2(rect.left() + 10.0, rect.center().y - 9.0), Vec2::splat(18.0));
    let mut color = doc.meta.background_color;
    color[3] = 1.0;
    painter.rect_filled(swatch, t.radius_sm, widgets::color32(color).gamma_multiply(if visible { 1.0 } else { 0.4 }));
    painter.rect_stroke(swatch, t.radius_sm, Stroke::new(1.0, t.card_border), egui::StrokeKind::Outside);
    painter.text(
        egui::pos2(swatch.right() + 12.0, rect.center().y),
        Align2::LEFT_CENTER,
        "Background color",
        theme::medium(12.5),
        if visible { t.text } else { t.text_faint },
    );
    if eye.hovered() {
        painter.rect_filled(eye_rect, t.radius_sm, t.pressed);
    }
    icons::image(if visible { "eye" } else { "eye-off" }, 15.0, if visible { t.icon } else { t.text_faint })
        .paint_at(ui, egui::Rect::from_center_size(eye_rect.center(), Vec2::splat(15.0)));
    if eye.on_hover_text(if visible { "Hide background" } else { "Show background" }).clicked() {
        doc.meta.background_hidden = !doc.meta.background_hidden;
        *changed = true;
    }
}

fn node_at_mut<'a>(nodes: &'a mut [Node], path: &[usize]) -> Option<&'a mut Node> {
    let (first, rest) = path.split_first()?;
    let node = nodes.get_mut(*first)?;
    if rest.is_empty() {
        return Some(node);
    }
    match node {
        Node::Group(g) => node_at_mut(&mut g.children, rest),
        Node::Layer(_) => None,
    }
}

/// Editable properties of the selected layer or group. Returns whether anything changed.
fn properties(ui: &mut Ui, view: &mut DocView) -> bool {
    let t = Tokens::get(ui.ctx());
    let Some(path) = view.selected.clone() else {
        widgets::section_label(ui, "Select a layer to edit its properties");
        return false;
    };
    let Some(node) = node_at_mut(&mut view.doc.layers, &path) else {
        view.selected = None;
        return false;
    };
    let mut changed = false;
    ui.label(RichText::new(node.display_name()).font(theme::semibold(13.0)));
    ui.add_space(2.0);
    let (hidden, opacity, blend) = match node {
        Node::Layer(l) => (&mut l.hidden, &mut l.opacity, &mut l.blend),
        Node::Group(g) => (&mut g.hidden, &mut g.opacity, &mut g.blend),
    };
    ui.spacing_mut().slider_width = (ui.available_width() - 140.0).clamp(60.0, 200.0);
    egui::Grid::new("props").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        ui.label(RichText::new("Opacity").color(t.text_dim));
        let mut percent = *opacity * 100.0;
        if ui.add(egui::Slider::new(&mut percent, 0.0..=100.0).suffix("%").fixed_decimals(0)).changed() {
            *opacity = percent / 100.0;
            changed = true;
        }
        ui.end_row();

        ui.label(RichText::new("Blend mode").color(t.text_dim));
        egui::ComboBox::from_id_salt("blend").selected_text(blend.name()).width(150.0).height(360.0).show_ui(ui, |ui| {
            for mode in BlendMode::ALL {
                changed |= ui.selectable_value(blend, mode, mode.name()).changed();
            }
        });
        ui.end_row();

        ui.label(RichText::new("Visible").color(t.text_dim));
        let mut visible = !*hidden;
        if ui.checkbox(&mut visible, "").changed() {
            *hidden = !visible;
            changed = true;
        }
        ui.end_row();
    });
    if let Node::Layer(layer) = node {
        if let Some(mask) = &mut layer.mask {
            let mut enabled = !mask.hidden;
            if ui.checkbox(&mut enabled, "Layer mask enabled").changed() {
                mask.hidden = !enabled;
                changed = true;
            }
        }
        if layer.clipped {
            ui.label(RichText::new("Clipping mask: clipped to the layer below").size(11.5).color(t.text_faint));
        }
    }
    changed
}

fn info(ui: &mut Ui, view: &DocView) {
    let m = &view.doc.meta;
    let (w, h) = m.oriented_size();
    let none = || "None".to_string();
    egui::Grid::new("info").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
        widgets::property_row(ui, "Name", m.name.clone().unwrap_or_else(none));
        widgets::property_row(ui, "Author", m.author.clone().unwrap_or_else(none));
        widgets::property_row(ui, "Canvas", format!("{w} × {h} px"));
        widgets::property_row(ui, "Resolution", m.dpi.map_or_else(none, |d| format!("{d} dpi")));
        widgets::property_row(ui, "Orientation", format!("{}°", m.orientation.degrees()));
        widgets::property_row(ui, "Color profile", m.color_profile.as_ref().and_then(|p| p.name.clone()).unwrap_or_else(none));
        widgets::property_row(ui, "Strokes", m.stroke_count.map_or_else(none, |s| s.to_string()));
        widgets::property_row(ui, "Time spent", m.tracked_time_seconds.map_or_else(none, duration));
        widgets::property_row(ui, "Timelapse", format!("{} segments", view.doc.video_segments()));
        widgets::property_row(ui, "File size", format!("{:.1} MB", view.doc.file_size() as f64 / 1e6));
    });
}

fn duration(seconds: f64) -> String {
    let s = seconds.round() as u64;
    match (s / 3600, (s % 3600) / 60) {
        (0, m) => format!("{m}m {}s", s % 60),
        (h, m) => format!("{h}h {m}m"),
    }
}
