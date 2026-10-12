//! Menu bar: native on macOS, an egui bar above the toolbar elsewhere.

use egui::{Key, KeyboardShortcut, Modifiers};
use procreate::export::Format;

use crate::app::{Action, TabState, ViewerApp};

pub enum Item {
    Action(&'static str, Action, Option<KeyboardShortcut>),
    Separator,
}

fn cmd(key: Key) -> Option<KeyboardShortcut> {
    Some(KeyboardShortcut::new(Modifiers::COMMAND, key))
}

fn key(modifiers: Modifiers, key: Key) -> Option<KeyboardShortcut> {
    Some(KeyboardShortcut::new(modifiers, key))
}

pub const QUIT_SHORTCUT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Q);

/// Menus shared by both platforms. Quit and Minimize are placed per platform.
pub fn menus() -> [(&'static str, Vec<Item>); 3] {
    [
        (
            "File",
            vec![
                Item::Action("Open…", Action::Open, cmd(Key::O)),
                Item::Action("Export…", Action::Export, cmd(Key::E)),
                Item::Action("Export as PNG…", Action::ExportAs(Format::Png), None),
                Item::Action("Export as JPEG…", Action::ExportAs(Format::Jpeg), None),
                Item::Action("Export as PSD…", Action::ExportAs(Format::Psd), None),
                #[cfg(feature = "timelapse")]
                Item::Action("Export Timelapse as MP4…", Action::ExportTimelapse, None),
                Item::Separator,
                Item::Action("Close Tab", Action::CloseActive, cmd(Key::W)),
            ],
        ),
        (
            "View",
            vec![
                Item::Action("Zoom In", Action::ZoomIn, cmd(Key::Plus)),
                Item::Action("Zoom Out", Action::ZoomOut, cmd(Key::Minus)),
                Item::Action("Fit to Window", Action::FitToWindow, cmd(Key::Num0)),
                Item::Action("Actual Size", Action::ActualSize, cmd(Key::Num1)),
                Item::Separator,
                Item::Action("Rotate Clockwise", Action::RotateCw, key(Modifiers::NONE, Key::R)),
                Item::Action("Rotate Counter-clockwise", Action::RotateCcw, key(Modifiers::SHIFT, Key::R)),
                Item::Separator,
                Item::Action("Toggle Layers Panel", Action::ToggleDock, None),
                Item::Action("Cycle Theme", Action::ToggleTheme, None),
            ],
        ),
        ("Window", vec![Item::Action("Next Tab", Action::NextTab, key(Modifiers::CTRL, Key::Tab))]),
    ]
}

pub fn enabled(action: Action, app: &ViewerApp) -> bool {
    match action {
        #[cfg(feature = "timelapse")]
        Action::ExportTimelapse => app.active_tab().is_some_and(|tab| matches!(&tab.state, TabState::Ready(view) if view.doc.video_segments() > 0)),
        Action::Export
        | Action::ExportAs(_)
        | Action::ZoomIn
        | Action::ZoomOut
        | Action::FitToWindow
        | Action::ActualSize
        | Action::RotateCw
        | Action::RotateCcw => matches!(app.active_tab().map(|t| &t.state), Some(TabState::Ready(_))),
        Action::CloseActive | Action::NextTab => !app.tabs.is_empty(),
        _ => true,
    }
}

#[cfg(not(target_os = "macos"))]
pub fn bar(ui: &mut egui::Ui, app: &ViewerApp, actions: &mut Vec<Action>) {
    use egui::{Button, Frame, Margin, Panel};

    use crate::theme::Tokens;

    let [mut file, view, mut window] = menus();
    file.1.extend([Item::Separator, Item::Action("Quit", Action::Quit, Some(QUIT_SHORTCUT))]);
    window.1.insert(0, Item::Action("Minimize", Action::Minimize, None));

    let t = Tokens::get(ui.ctx());
    Panel::top("menu_bar").frame(Frame::NONE.fill(t.chrome).inner_margin(Margin::symmetric(8, 2))).show(ui, |ui| {
        egui::MenuBar::new().ui(ui, |ui| {
            for (title, items) in [file, view, window] {
                ui.menu_button(title, |ui| {
                    for item in items {
                        match item {
                            Item::Separator => {
                                ui.separator();
                            }
                            Item::Action(label, action, shortcut) => {
                                let mut button = Button::new(label);
                                if let Some(s) = shortcut {
                                    button = button.shortcut_text(ui.ctx().format_shortcut(&s));
                                }
                                if ui.add_enabled(enabled(action, app), button).clicked() {
                                    actions.push(action);
                                }
                            }
                        }
                    }
                });
            }
        });
    });
}

/// The macOS menu bar. Items with a Command shortcut own it, so egui skips those.
#[cfg(target_os = "macos")]
pub struct Native {
    _menu: muda::Menu,
    items: Vec<(muda::MenuItem, Action, bool)>,
    events: std::sync::mpsc::Receiver<muda::MenuId>,
}

#[cfg(target_os = "macos")]
impl Native {
    /// Must run on the main thread once the app has finished launching.
    pub fn install(ctx: &egui::Context) -> muda::Result<Self> {
        use muda::{AboutMetadata, Menu, PredefinedMenuItem as P, Submenu};

        let (tx, events) = std::sync::mpsc::channel();
        let repaint = ctx.clone();
        muda::MenuEvent::set_event_handler(Some(move |event: muda::MenuEvent| {
            let _ = tx.send(event.id);
            repaint.request_repaint();
        }));

        let mut items = Vec::new();
        let quit = native_item(&mut items, "Quit Procreate Toolbox", Action::Quit, Some(QUIT_SHORTCUT))?;
        let about = AboutMetadata { name: Some("Procreate Toolbox".into()), version: Some(env!("CARGO_PKG_VERSION").into()), ..Default::default() };
        let app_menu = Submenu::with_items(
            "Procreate Toolbox",
            true,
            &[
                &P::about(None, Some(about)),
                &P::separator(),
                &P::services(None),
                &P::separator(),
                &P::hide(None),
                &P::hide_others(None),
                &P::show_all(None),
                &P::separator(),
                &quit,
            ],
        )?;

        let [file, view, window] = menus().map(|(title, model)| -> muda::Result<Submenu> {
            let submenu = Submenu::new(title, true);
            for item in model {
                match item {
                    Item::Separator => submenu.append(&P::separator())?,
                    Item::Action(label, action, shortcut) => submenu.append(&native_item(&mut items, label, action, shortcut)?)?,
                }
            }
            Ok(submenu)
        });
        let (file, view, window) = (file?, view?, window?);
        view.append_items(&[&P::separator(), &P::fullscreen(None)])?;
        window.prepend_items(&[&P::minimize(None), &P::maximize(None), &P::separator()])?;

        let menu = Menu::with_items(&[&app_menu, &file, &view, &window])?;
        menu.init_for_nsapp();
        window.set_as_windows_menu_for_nsapp();
        Ok(Self { _menu: menu, items, events })
    }

    pub fn poll(&self) -> Vec<Action> {
        self.events.try_iter().filter_map(|id| self.items.iter().find(|(item, ..)| *item.id() == id).map(|(_, action, _)| *action)).collect()
    }

    pub fn sync(&mut self, app: &ViewerApp) {
        for (item, action, shown) in &mut self.items {
            let now = enabled(*action, app);
            if now != *shown {
                item.set_enabled(now);
                *shown = now;
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn native_item(
    items: &mut Vec<(muda::MenuItem, Action, bool)>,
    label: &str,
    action: Action,
    shortcut: Option<KeyboardShortcut>,
) -> muda::Result<muda::MenuItem> {
    let item = muda::MenuItem::new(label, true, None);
    item.set_key_accelerator(shortcut.filter(|s| s.modifiers.command).map(accelerator))?;
    items.push((item.clone(), action, true));
    Ok(item)
}

#[cfg(target_os = "macos")]
pub fn accelerator(shortcut: KeyboardShortcut) -> muda::accelerator::KeyAccelerator {
    use muda::accelerator::{Key as MKey, KeyAccelerator, Modifiers as M};

    let mut mods = M::empty();
    for (on, m) in [(shortcut.modifiers.command, M::META), (shortcut.modifiers.shift, M::SHIFT), (shortcut.modifiers.alt, M::ALT)] {
        if on {
            mods |= m;
        }
    }
    let key = match shortcut.logical_key {
        Key::Plus => "+",
        Key::Minus => "-",
        other => other.name(),
    };
    KeyAccelerator::new(mods, MKey::Character(key.to_lowercase()))
}
