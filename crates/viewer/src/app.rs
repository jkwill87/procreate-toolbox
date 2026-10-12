use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use egui::{Key, KeyboardShortcut, Modifiers, TextureHandle, TextureOptions};
use procreate::Document;
use procreate::export::{ExportOptions, Format};
use serde::{Deserialize, Serialize};

use crate::canvas::{CanvasImage, ViewState};
use crate::jobs::{self, JobResult, Jobs, Loaded, TabId};
use crate::menu;
use crate::panels;
use crate::theme::{self, ThemeChoice};

const PREFS_KEY: &str = "prefs";
const TOAST_SECONDS: f64 = 5.0;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub theme: ThemeChoice,
    pub show_dock: bool,
    /// Last format picked, reused by plain Export.
    pub export_format: Format,
}

impl Default for Prefs {
    fn default() -> Self {
        Self { theme: ThemeChoice::System, show_dock: true, export_format: Format::Png }
    }
}

pub struct Tab {
    pub id: TabId,
    pub path: PathBuf,
    pub title: String,
    pub state: TabState,
}

pub enum TabState {
    Loading,
    Failed(String),
    Ready(Box<DocView>),
}

/// An open document plus everything the UI needs to show and edit it.
pub struct DocView {
    pub doc: Document,
    pub image: CanvasImage,
    pub thumbnails: HashMap<String, TextureHandle>,
    pub view: ViewState,
    /// Path of indices into the layer tree.
    pub selected: Option<Vec<usize>>,
    pub collapsed: HashSet<Vec<usize>>,
    generation: u64,
    rendering: bool,
    /// Layer edits since the last composite was requested.
    pub dirty: bool,
}

impl DocView {
    pub fn is_rendering(&self) -> bool {
        self.rendering || self.dirty
    }
}

pub struct Toast {
    pub text: String,
    pub error: bool,
    pub expires: f64,
}

/// Things panels and menus ask for; applied after drawing so they only borrow state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Open,
    /// Export in the last format picked.
    Export,
    ExportAs(Format),
    #[cfg(feature = "timelapse")]
    ExportTimelapse,
    CloseTab(usize),
    CloseActive,
    SelectTab(usize),
    NextTab,
    ToggleTheme,
    ToggleDock,
    ZoomIn,
    ZoomOut,
    FitToWindow,
    ActualSize,
    RotateCw,
    RotateCcw,
    /// macOS uses the native Window menu item instead.
    #[cfg(not(target_os = "macos"))]
    Minimize,
    Quit,
}

pub struct ViewerApp {
    pub tabs: Vec<Tab>,
    pub active: Option<usize>,
    pub prefs: Prefs,
    pub toasts: Vec<Toast>,
    jobs: Jobs,
    next_id: TabId,
    fonts_ready: bool,
    /// Set from `PROCREATE_TOOLBOX_SCREENSHOT`: save a screenshot there once
    /// everything has loaded, then quit. Used to check the UI from scripts.
    screenshot: Option<(PathBuf, bool)>,
    screenshot_image: Option<std::sync::Arc<egui::ColorImage>>,
    #[cfg(target_os = "macos")]
    native_menu: Option<menu::Native>,
    /// Native menu picks, applied in `ui` where the frame is available.
    pending: Vec<Action>,
}

impl ViewerApp {
    pub fn new(cc: &eframe::CreationContext<'_>, files: Vec<PathBuf>) -> Self {
        let ctx = &cc.egui_ctx;
        let prefs: Prefs = cc.storage.and_then(|s| eframe::get_value(s, PREFS_KEY)).unwrap_or_default();
        theme::install_fonts(ctx);
        egui_extras::install_image_loaders(ctx);
        theme::apply(ctx, prefs.theme);
        ctx.options_mut(|o| o.zoom_with_keyboard = false);

        let screenshot = std::env::var_os("PROCREATE_TOOLBOX_SCREENSHOT").map(|p| (PathBuf::from(p), false));
        let mut app = Self {
            tabs: Vec::new(),
            active: None,
            prefs,
            toasts: Vec::new(),
            jobs: Jobs::new(ctx.clone()),
            next_id: 1,
            fonts_ready: false,
            screenshot,
            screenshot_image: None,
            #[cfg(target_os = "macos")]
            native_menu: None,
            pending: Vec::new(),
        };
        for file in files {
            app.open(file);
        }
        app
    }

    /// Installs the macOS menu bar. Kept out of `new` so tests never touch AppKit.
    #[cfg(target_os = "macos")]
    pub fn with_native_menu(mut self, ctx: &egui::Context) -> Self {
        match menu::Native::install(ctx) {
            Ok(native) => self.native_menu = Some(native),
            Err(err) => eprintln!("could not create the menu bar: {err}"),
        }
        self
    }

    pub fn active_tab(&self) -> Option<&Tab> {
        self.active.and_then(|i| self.tabs.get(i))
    }

    pub fn active_view_mut(&mut self) -> Option<&mut DocView> {
        match self.active.and_then(|i| self.tabs.get_mut(i)).map(|t| &mut t.state) {
            Some(TabState::Ready(view)) => Some(view),
            _ => None,
        }
    }

    pub fn open(&mut self, path: PathBuf) {
        if let Some(i) = self.tabs.iter().position(|t| t.path == path) {
            self.active = Some(i);
            return;
        }
        let id = self.next_id;
        self.next_id += 1;
        let title = path.file_stem().map_or_else(|| path.display().to_string(), |s| s.to_string_lossy().into_owned());
        self.tabs.push(Tab { id, path: path.clone(), title, state: TabState::Loading });
        self.active = Some(self.tabs.len() - 1);
        self.jobs.spawn("load", move || JobResult::Loaded { tab: id, result: jobs::load(path) });
    }

    fn close_tab(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        self.tabs.remove(index);
        self.active = match self.active {
            _ if self.tabs.is_empty() => None,
            Some(a) if a > index => Some(a - 1),
            Some(a) => Some(a.min(self.tabs.len() - 1)),
            None => None,
        };
    }

    pub fn toast(&mut self, ctx: &egui::Context, text: impl Into<String>, error: bool) {
        let now = ctx.input(|i| i.time);
        self.toasts.push(Toast { text: text.into(), error, expires: now + TOAST_SECONDS });
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(TOAST_SECONDS));
    }

    fn show_open_dialog(&mut self, frame: &eframe::Frame) {
        let mut dialog = rfd::AsyncFileDialog::new().set_title("Open Procreate files").add_filter("Procreate", &["procreate"]).set_parent(frame);
        if let Some(dir) = self.active_tab().and_then(|t| t.path.parent()) {
            dialog = dialog.set_directory(dir);
        }
        let picked = dialog.pick_files();
        self.jobs.spawn("open dialog", move || match pollster::block_on(picked) {
            Some(files) => JobResult::Picked(files.iter().map(|f| f.path().to_owned()).collect()),
            None => JobResult::Cancelled,
        });
    }

    /// One format per dialog: the macOS save panel merges filters and shows no type picker.
    fn show_export_dialog(&mut self, frame: &eframe::Frame, format: Format) {
        let Some(tab) = self.active_tab() else { return };
        let TabState::Ready(view) = &tab.state else { return };
        let doc = view.doc.clone();
        let extensions: &[&str] = match format {
            Format::Jpeg => &["jpg", "jpeg"],
            _ => &[format.extension()],
        };
        let mut dialog = rfd::AsyncFileDialog::new()
            .set_title(format!("Export as {}", format.label()))
            .add_filter(format.label(), extensions)
            .set_file_name(format!("{}.{}", tab.title, format.extension()))
            .set_parent(frame);
        if let Some(dir) = tab.path.parent() {
            dialog = dialog.set_directory(dir);
        }
        let picked = dialog.save_file();
        self.prefs.export_format = format;
        self.jobs.spawn("export", move || {
            let Some(handle) = pollster::block_on(picked) else { return JobResult::Cancelled };
            JobResult::Exported(export(&doc, handle.path(), format))
        });
    }

    #[cfg(feature = "timelapse")]
    fn show_timelapse_dialog(&mut self, frame: &eframe::Frame) {
        let Some(tab) = self.active_tab() else { return };
        let TabState::Ready(view) = &tab.state else { return };
        let doc = view.doc.clone();
        let source = tab.path.clone();
        let mut dialog = rfd::AsyncFileDialog::new()
            .set_title("Export Timelapse as MP4")
            .add_filter("MP4", &["mp4"])
            .set_file_name(format!("{}.mp4", tab.title))
            .set_parent(frame);
        if let Some(dir) = tab.path.parent() {
            dialog = dialog.set_directory(dir);
        }
        let picked = dialog.save_file();
        self.jobs.spawn("export timelapse", move || {
            let Some(handle) = pollster::block_on(picked) else { return JobResult::Cancelled };
            let mut path = handle.path().to_owned();
            if path.extension().is_none() {
                path.set_extension("mp4");
            }
            let result = if path == source {
                Err("refusing to replace the source document".into())
            } else {
                doc.export_timelapse(&path, true).map(|_| path).map_err(|e| e.to_string())
            };
            JobResult::Exported(result)
        });
    }

    fn apply(&mut self, ctx: &egui::Context, frame: &eframe::Frame, action: Action) {
        match action {
            Action::Open => self.show_open_dialog(frame),
            Action::Export => self.show_export_dialog(frame, self.prefs.export_format),
            Action::ExportAs(format) => self.show_export_dialog(frame, format),
            #[cfg(feature = "timelapse")]
            Action::ExportTimelapse => self.show_timelapse_dialog(frame),
            Action::CloseTab(i) => self.close_tab(i),
            Action::CloseActive => {
                if let Some(i) = self.active {
                    self.close_tab(i);
                }
            }
            Action::SelectTab(i) => self.active = Some(i.min(self.tabs.len().saturating_sub(1))),
            Action::NextTab => {
                if !self.tabs.is_empty() {
                    self.active = Some((self.active.unwrap_or(0) + 1) % self.tabs.len());
                }
            }
            Action::ToggleTheme => {
                self.prefs.theme = self.prefs.theme.next();
                theme::apply(ctx, self.prefs.theme);
                self.toast(ctx, format!("Theme: {}", self.prefs.theme.label()), false);
            }
            Action::ToggleDock => self.prefs.show_dock = !self.prefs.show_dock,
            #[cfg(not(target_os = "macos"))]
            Action::Minimize => ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)),
            Action::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Action::ZoomIn | Action::ZoomOut | Action::FitToWindow | Action::ActualSize | Action::RotateCw | Action::RotateCcw => {
                if let Some(view) = self.active_view_mut() {
                    apply_view(&mut view.view, action);
                }
            }
        }
    }

    fn handle_job(&mut self, ctx: &egui::Context, result: JobResult) {
        match result {
            JobResult::Loaded { tab, result } => {
                let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab) else { return };
                t.state = match result {
                    Ok(loaded) => TabState::Ready(Box::new(doc_view(ctx, tab, *loaded))),
                    Err(err) => TabState::Failed(err),
                };
            }
            JobResult::Rendered { tab, generation, result } => {
                let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab) else { return };
                let TabState::Ready(view) = &mut t.state else { return };
                if generation != view.generation {
                    return;
                }
                view.rendering = false;
                match result {
                    Ok(img) => view.image = CanvasImage::upload(ctx, &format!("doc-{tab}"), &img),
                    Err(err) => {
                        let msg = format!("Render failed: {err}");
                        self.toast(ctx, msg, true);
                    }
                }
            }
            JobResult::Picked(paths) => paths.into_iter().for_each(|p| self.open(p)),
            JobResult::Exported(Ok(path)) => self.toast(ctx, format!("Exported {}", path.display()), false),
            JobResult::Exported(Err(err)) => self.toast(ctx, format!("Export failed: {err}"), true),
            JobResult::Cancelled => {}
        }
    }

    /// Starts a composite for any document with pending edits, one at a time each.
    fn schedule_renders(&mut self) {
        for tab in &mut self.tabs {
            let TabState::Ready(view) = &mut tab.state else { continue };
            if view.dirty && !view.rendering {
                view.dirty = false;
                view.rendering = true;
                view.generation += 1;
                let (id, generation, doc) = (tab.id, view.generation, view.doc.clone());
                self.jobs.spawn("render", move || JobResult::Rendered { tab: id, generation, result: jobs::render(doc) });
            }
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let shortcut = |s: KeyboardShortcut| ctx.input_mut(|i| i.consume_shortcut(&s));
        let unfocused = ctx.memory(|m| m.focused().is_none());
        let native = self.has_native_menu();
        let quit = menu::Item::Action("Quit", Action::Quit, Some(menu::QUIT_SHORTCUT));
        let mut bound: Vec<(KeyboardShortcut, Action)> = menu::menus()
            .into_iter()
            .flat_map(|(_, items)| items)
            .chain([quit])
            .filter_map(|item| match item {
                menu::Item::Action(_, action, Some(s)) => Some((s, action)),
                _ => None,
            })
            // The native menu handles its own Command shortcuts.
            .filter(|(s, _)| !(native && s.modifiers.command))
            .collect();
        // Unset Shift matches either way, so try Shift R before R.
        bound.sort_by_key(|(s, _)| std::cmp::Reverse(s.modifiers.shift));
        for (s, action) in bound {
            if (s.modifiers.command || s.modifiers.ctrl || unfocused) && shortcut(s) {
                actions.push(action);
            }
        }
        if !unfocused {
            return;
        }
        let aliases = [
            (KeyboardShortcut::new(Modifiers::COMMAND, Key::Equals), Action::ZoomIn),
            (KeyboardShortcut::new(Modifiers::NONE, Key::Plus), Action::ZoomIn),
            (KeyboardShortcut::new(Modifiers::NONE, Key::Equals), Action::ZoomIn),
            (KeyboardShortcut::new(Modifiers::NONE, Key::Minus), Action::ZoomOut),
            (KeyboardShortcut::new(Modifiers::NONE, Key::Num0), Action::FitToWindow),
            (KeyboardShortcut::new(Modifiers::NONE, Key::Num1), Action::ActualSize),
        ];
        for (s, action) in aliases {
            if menu::enabled(action, self) && shortcut(s) {
                actions.push(action);
            }
        }
    }

    fn has_native_menu(&self) -> bool {
        #[cfg(target_os = "macos")]
        return self.native_menu.is_some();
        #[cfg(not(target_os = "macos"))]
        false
    }
}

impl ViewerApp {
    fn take_screenshot(&mut self, ctx: &egui::Context) {
        let Some((path, requested)) = &mut self.screenshot else { return };
        ctx.request_repaint();
        let idle = self.tabs.iter().all(|t| match &t.state {
            TabState::Loading => false,
            TabState::Ready(view) => !view.is_rendering(),
            TabState::Failed(_) => true,
        });
        if !*requested && idle && ctx.cumulative_frame_nr() > 30 {
            *requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }
        if let Some(image) = self.screenshot_image.take() {
            let [w, h] = image.size;
            let bytes: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
            if let Some(img) = image::RgbaImage::from_raw(w as u32, h as u32, bytes)
                && let Err(err) = img.save(&*path)
            {
                eprintln!("could not save screenshot: {err}");
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

fn apply_view(v: &mut ViewState, action: Action) {
    match action {
        Action::ZoomIn => v.zoom_in(),
        Action::ZoomOut => v.zoom_out(),
        Action::FitToWindow => v.fit_pending = true,
        Action::ActualSize => v.actual_size(),
        Action::RotateCw => v.rotate(true),
        Action::RotateCcw => v.rotate(false),
        _ => {}
    }
}

/// An extension typed in the dialog wins over the format the dialog was opened for.
fn export(doc: &Document, path: &Path, fallback: Format) -> Result<PathBuf, String> {
    let mut path = path.to_owned();
    let format = match Format::from_path(&path) {
        Some(f) => f,
        None => {
            path.set_extension(fallback.extension());
            fallback
        }
    };
    doc.export(&path, format, &ExportOptions::default()).map_err(|e| e.to_string())?;
    Ok(path)
}

fn doc_view(ctx: &egui::Context, tab: TabId, loaded: Loaded) -> DocView {
    let thumbnails = loaded
        .thumbnails
        .iter()
        .map(|(uuid, img)| {
            let color = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
            (uuid.clone(), ctx.load_texture(format!("thumb-{tab}-{uuid}"), color, TextureOptions::LINEAR))
        })
        .collect();
    DocView {
        image: CanvasImage::upload(ctx, &format!("doc-{tab}"), &loaded.image),
        doc: loaded.doc,
        thumbnails,
        view: ViewState::default(),
        selected: None,
        collapsed: HashSet::new(),
        generation: 0,
        rendering: false,
        dirty: false,
    }
}

impl eframe::App for ViewerApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        for result in self.jobs.poll() {
            self.handle_job(ctx, result);
        }
        self.schedule_renders();

        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_owned()).collect());
        for path in dropped {
            self.open(path);
        }
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            ctx.request_repaint();
        }

        let now = ctx.input(|i| i.time);
        self.toasts.retain(|t| t.expires > now);

        let title = match self.active_tab() {
            Some(tab) => format!("{} · Procreate Toolbox", tab.title),
            None => "Procreate Toolbox".to_string(),
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        self.take_screenshot(ctx);

        #[cfg(target_os = "macos")]
        if let Some(mut native) = self.native_menu.take() {
            self.pending.extend(native.poll());
            native.sync(self);
            self.native_menu = Some(native);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        // Fonts registered in `new` only exist from the second frame on.
        if !self.fonts_ready {
            self.fonts_ready = true;
            ui.ctx().request_repaint();
            return;
        }
        let ctx = ui.ctx().clone();
        let mut actions = std::mem::take(&mut self.pending);
        self.handle_shortcuts(&ctx, &mut actions);
        panels::show(ui, self, &mut actions);
        for action in actions {
            self.apply(&ctx, frame, action);
        }
    }

    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        if self.screenshot.is_some() {
            for event in &raw_input.events {
                if let egui::Event::Screenshot { image, .. } = event {
                    self.screenshot_image = Some(image.clone());
                }
            }
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, PREFS_KEY, &self.prefs);
    }
}

#[cfg(test)]
mod tests {
    use egui_kittest::Harness;
    use procreate::Node;
    use procreate::testutil::{DocSpec, LayerSpec, NodeSpec, build, rect_layer};

    use super::*;

    fn harness(files: Vec<PathBuf>) -> Harness<'static, ViewerApp> {
        Harness::builder().with_size([1280.0, 820.0]).build_eframe(move |cc| ViewerApp::new(cc, files))
    }

    /// Steps until every tab has loaded and no composite is pending.
    fn settle(h: &mut Harness<'static, ViewerApp>) {
        for _ in 0..2000 {
            h.step();
            let busy = h.state().tabs.iter().any(|t| match &t.state {
                TabState::Loading => true,
                TabState::Ready(v) => v.is_rendering(),
                TabState::Failed(_) => false,
            });
            if !busy {
                h.run_steps(3);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("viewer did not settle");
    }

    fn fixture(dir: &Path) -> PathBuf {
        let mut spec = DocSpec::new(120, 80, 64);
        spec.layers = vec![
            NodeSpec::Layer(LayerSpec::new("Top", rect_layer(120, 80, (60, 0, 60, 80), [0, 0, 255, 255]))),
            NodeSpec::Group {
                name: "Group".into(),
                hidden: false,
                opacity: None,
                children: vec![NodeSpec::Layer(LayerSpec::new("Ink", rect_layer(120, 80, (0, 0, 60, 80), [255, 0, 0, 255])))],
            },
        ];
        let path = dir.join("fixture.procreate");
        std::fs::write(&path, build(&spec)).unwrap();
        path
    }

    #[test]
    fn opens_documents_and_recomposites_after_edits() {
        let dir = tempfile::tempdir().unwrap();
        let path = fixture(dir.path());
        let mut h = harness(vec![path.clone(), dir.path().join("missing.procreate")]);
        settle(&mut h);

        let app = h.state_mut();
        assert_eq!(app.tabs.len(), 2);
        assert!(matches!(app.tabs[1].state, TabState::Failed(_)));
        app.active = Some(0);
        let view = app.active_view_mut().expect("first tab loaded");
        assert_eq!(view.image.size, [120, 80]);
        assert_eq!(view.thumbnails.len(), 2);
        let generation = view.generation;

        let Node::Layer(top) = &mut view.doc.layers[0] else { panic!("expected a layer") };
        top.hidden = true;
        view.dirty = true;
        settle(&mut h);
        let view = h.state_mut().active_view_mut().unwrap();
        assert_eq!(view.generation, generation + 1);

        // Opening the same path again focuses the existing tab.
        h.state_mut().open(path);
        assert_eq!(h.state().tabs.len(), 2);
        assert_eq!(h.state().active, Some(0));
    }

    #[test]
    fn menu_items_follow_document_state() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = harness(Vec::new());
        h.run_steps(3);
        let app = h.state();
        assert!(menu::enabled(Action::Open, app));
        assert!(!menu::enabled(Action::Export, app));
        assert!(!menu::enabled(Action::ExportAs(Format::Psd), app));
        assert!(!menu::enabled(Action::CloseActive, app));

        h.state_mut().open(fixture(dir.path()));
        settle(&mut h);
        let app = h.state_mut();
        assert!(menu::enabled(Action::Export, app));
        assert!(menu::enabled(Action::ZoomIn, app));

        app.tabs[0].state = TabState::Loading;
        assert!(!menu::enabled(Action::Export, app));
        assert!(!menu::enabled(Action::RotateCw, app));
        assert!(menu::enabled(Action::CloseActive, app));
    }

    #[cfg(feature = "timelapse")]
    #[test]
    fn timelapse_action_requires_a_recording_and_export_reports_completion() {
        let dir = tempfile::tempdir().unwrap();
        let path = fixture(dir.path());
        let mut h = harness(vec![path.clone()]);
        settle(&mut h);
        assert!(!menu::enabled(Action::ExportTimelapse, h.state()));
        let segment = procreate::testutil::timelapse_segment(false, vec![]);
        let bytes = procreate::testutil::with_entries(std::fs::read(path).unwrap(), &[("video/segments/segment-1.mp4", &segment)]);
        let doc = Document::from_bytes(bytes).unwrap();
        h.state_mut().active_view_mut().unwrap().doc = doc.clone();
        assert!(menu::enabled(Action::ExportTimelapse, h.state()));
        let path = dir.path().join("recording.mp4");
        let job_path = path.clone();
        h.state_mut()
            .jobs
            .spawn("export timelapse", move || JobResult::Exported(doc.export_timelapse(&job_path, false).map(|_| job_path).map_err(|e| e.to_string())));
        for _ in 0..1000 {
            h.step();
            if h.state().toasts.iter().any(|t| t.text.contains("recording.mp4")) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(path.is_file());
        assert!(h.state().toasts.iter().any(|t| !t.error && t.text.contains("recording.mp4")));
    }

    #[test]
    fn view_shortcuts_drive_actions() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = harness(vec![fixture(dir.path())]);
        settle(&mut h);

        h.key_press_modifiers(Modifiers::SHIFT, Key::R);
        h.run_steps(2);
        assert_eq!(h.state_mut().active_view_mut().unwrap().view.quarter_turns, 3);
        h.key_press(Key::R);
        h.run_steps(2);
        let view = &h.state_mut().active_view_mut().unwrap().view;
        assert_eq!(view.quarter_turns, 0);

        h.key_press_modifiers(Modifiers::COMMAND, Key::W);
        h.run_steps(2);
        assert!(h.state().tabs.is_empty());
    }

    #[test]
    fn export_uses_picked_format_unless_an_extension_was_typed() {
        let dir = tempfile::tempdir().unwrap();
        let doc = Document::open(fixture(dir.path())).unwrap();

        let path = export(&doc, &dir.path().join("out"), Format::Psd).unwrap();
        assert_eq!(path, dir.path().join("out.psd"));
        assert_eq!(&std::fs::read(&path).unwrap()[..4], b"8BPS");

        let path = export(&doc, &dir.path().join("typed.jpg"), Format::Png).unwrap();
        assert_eq!(path, dir.path().join("typed.jpg"));
        assert_eq!(&std::fs::read(&path).unwrap()[..2], [0xFF, 0xD8]);
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn menu_bar_applies_actions() {
        use egui_kittest::kittest::Queryable;

        let dir = tempfile::tempdir().unwrap();
        let mut h = harness(vec![fixture(dir.path())]);
        settle(&mut h);

        h.get_by_label("View").click();
        h.run_steps(2);
        h.get_by_label_contains("Rotate Clockwise").click();
        h.run_steps(2);
        assert_eq!(h.state_mut().active_view_mut().unwrap().view.quarter_turns, 1);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn native_accelerators_use_logical_keys() {
        use muda::accelerator::{Key as MKey, KeyAccelerator, Modifiers as M};

        let accel = |key| menu::accelerator(KeyboardShortcut::new(Modifiers::COMMAND, key));
        assert_eq!(accel(Key::O), KeyAccelerator::new(M::META, MKey::Character("o".into())));
        assert_eq!(accel(Key::Plus), KeyAccelerator::new(M::META, MKey::Character("+".into())));
        assert_eq!(accel(Key::Minus), KeyAccelerator::new(M::META, MKey::Character("-".into())));
        assert_eq!(accel(Key::Num0), KeyAccelerator::new(M::META, MKey::Character("0".into())));
    }

    /// Renders the UI to PNGs for a visual check. Needs a GPU, so it only runs
    /// on request: `PROCREATE_TOOLBOX_UI_SHOTS=<dir> cargo test -p procreate-toolbox-viewer -- --ignored`.
    /// Uses `PROCREATE_SAMPLES` files when set, otherwise a synthetic document.
    #[test]
    #[ignore]
    fn render_screenshots() {
        let out = PathBuf::from(std::env::var("PROCREATE_TOOLBOX_UI_SHOTS").expect("set PROCREATE_TOOLBOX_UI_SHOTS"));
        std::fs::create_dir_all(&out).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let files = match std::env::var("PROCREATE_SAMPLES") {
            Ok(samples) => {
                let mut files: Vec<_> = std::fs::read_dir(samples)
                    .unwrap()
                    .filter_map(|e| e.ok().map(|e| e.path()))
                    .filter(|p| p.extension().is_some_and(|e| e == "procreate"))
                    .collect();
                files.sort();
                files.truncate(3);
                files
            }
            Err(_) => vec![fixture(dir.path())],
        };

        let mut h = Harness::builder().with_size([1280.0, 820.0]).with_pixels_per_point(2.0).wgpu().build_eframe(|cc| ViewerApp::new(cc, Vec::new()));
        h.run_steps(3);
        h.render().unwrap().save(out.join("empty.png")).unwrap();

        for file in files {
            h.state_mut().open(file);
        }
        settle(&mut h);
        if let Some(view) = h.state_mut().active_view_mut() {
            view.selected = Some(vec![0]);
        }
        h.run_steps(3);
        h.render().unwrap().save(out.join("dark.png")).unwrap();

        theme::apply(&h.ctx, ThemeChoice::Light);
        if let Some(view) = h.state_mut().active_view_mut() {
            view.view.rotate(true);
        }
        h.run_steps(3);
        h.render().unwrap().save(out.join("light-rotated.png")).unwrap();
    }
}
