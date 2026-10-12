//! Colour tokens, fonts and the mapping onto egui's `Visuals`/`Style`.
//! Widgets read colours from [`Tokens::get`] rather than hard-coding them.

use std::sync::Arc;

use egui::style::ScrollStyle;
use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle, Visuals};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ThemeChoice {
    #[default]
    System,
    Dark,
    Light,
}

impl ThemeChoice {
    pub fn next(self) -> Self {
        match self {
            ThemeChoice::System => ThemeChoice::Dark,
            ThemeChoice::Dark => ThemeChoice::Light,
            ThemeChoice::Light => ThemeChoice::System,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ThemeChoice::System => "System appearance",
            ThemeChoice::Dark => "Dark",
            ThemeChoice::Light => "Light",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tokens {
    pub dark: bool,
    pub chrome: Color32,
    pub canvas: Color32,
    pub dock: Color32,
    pub card: Color32,
    pub card_border: Color32,
    pub field: Color32,
    pub field_border: Color32,
    pub hover: Color32,
    pub pressed: Color32,
    pub text: Color32,
    pub text_dim: Color32,
    pub text_faint: Color32,
    pub icon: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub accent_text: Color32,
    pub separator: Color32,
    pub shadow: Color32,
    pub row_selected: Color32,
    pub checker_light: Color32,
    pub checker_dark: Color32,
    pub danger: Color32,
    pub radius_sm: f32,
    pub radius: f32,
    pub radius_lg: f32,
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

impl Tokens {
    pub const DARK: Tokens = Tokens {
        dark: true,
        chrome: rgb(50, 50, 50),
        canvas: rgb(36, 36, 36),
        dock: rgb(44, 44, 44),
        card: rgb(50, 50, 50),
        card_border: rgb(30, 30, 30),
        field: rgb(36, 36, 36),
        field_border: rgb(74, 74, 74),
        hover: rgb(66, 66, 66),
        pressed: rgb(78, 78, 78),
        text: rgb(222, 222, 222),
        text_dim: rgb(178, 178, 178),
        text_faint: rgb(128, 128, 128),
        icon: rgb(200, 200, 200),
        accent: rgb(55, 142, 240),
        accent_soft: rgb(62, 78, 100),
        accent_text: Color32::WHITE,
        separator: rgb(30, 30, 30),
        shadow: Color32::from_black_alpha(150),
        row_selected: rgb(70, 82, 98),
        checker_light: rgb(204, 204, 204),
        checker_dark: rgb(170, 170, 170),
        danger: rgb(236, 91, 98),
        radius_sm: 3.0,
        radius: 4.0,
        radius_lg: 6.0,
    };

    pub const LIGHT: Tokens = Tokens {
        dark: false,
        chrome: rgb(240, 240, 240),
        canvas: rgb(214, 214, 214),
        dock: rgb(232, 232, 232),
        card: rgb(248, 248, 248),
        card_border: rgb(204, 204, 204),
        field: rgb(255, 255, 255),
        field_border: rgb(190, 190, 190),
        hover: rgb(222, 222, 222),
        pressed: rgb(206, 206, 206),
        text: rgb(34, 34, 34),
        text_dim: rgb(84, 84, 84),
        text_faint: rgb(128, 128, 128),
        icon: rgb(64, 64, 64),
        accent: rgb(20, 115, 230),
        accent_soft: rgb(205, 223, 247),
        accent_text: Color32::WHITE,
        separator: rgb(208, 208, 208),
        shadow: Color32::from_black_alpha(60),
        row_selected: rgb(205, 223, 247),
        checker_light: rgb(255, 255, 255),
        checker_dark: rgb(224, 224, 224),
        danger: rgb(214, 54, 64),
        radius_sm: 3.0,
        radius: 4.0,
        radius_lg: 6.0,
    };

    pub fn get(ctx: &egui::Context) -> Tokens {
        if ctx.theme() == egui::Theme::Dark { Tokens::DARK } else { Tokens::LIGHT }
    }
}

pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("medium".into()))
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

/// Registers Inter for UI text and JetBrains Mono for numbers. Takes effect on
/// the next frame, so callers must not use the named families until then.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let fonts_to_add: [(&str, &'static [u8]); 4] = [
        ("Inter-Regular", include_bytes!("../../../assets/fonts/Inter-Regular.ttf")),
        ("Inter-Medium", include_bytes!("../../../assets/fonts/Inter-Medium.ttf")),
        ("Inter-SemiBold", include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf")),
        ("JetBrainsMono-Regular", include_bytes!("../../../assets/fonts/JetBrainsMono-Regular.ttf")),
    ];
    for (name, bytes) in fonts_to_add {
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
    }
    fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "Inter-Regular".into());
    fonts.families.entry(FontFamily::Monospace).or_default().insert(0, "JetBrainsMono-Regular".into());
    let proportional = fonts.families[&FontFamily::Proportional].clone();
    for (family, primary) in [("medium", "Inter-Medium"), ("semibold", "Inter-SemiBold")] {
        let mut stack = vec![primary.to_string()];
        stack.extend(proportional.iter().cloned());
        fonts.families.insert(FontFamily::Name(family.into()), stack);
    }
    ctx.set_fonts(fonts);
}

fn visuals_for(t: &Tokens) -> Visuals {
    let mut v = if t.dark { Visuals::dark() } else { Visuals::light() };
    v.panel_fill = t.chrome;
    v.window_fill = t.card;
    v.window_stroke = Stroke::new(1.0, t.card_border);
    v.extreme_bg_color = t.field;
    v.faint_bg_color = t.card;
    v.code_bg_color = t.field;
    v.override_text_color = Some(t.text);
    v.hyperlink_color = t.accent;
    v.error_fg_color = t.danger;
    v.window_corner_radius = CornerRadius::same(t.radius_lg as u8);
    v.menu_corner_radius = CornerRadius::same(t.radius as u8);
    v.window_shadow = egui::Shadow { offset: [0, 10], blur: 32, spread: 0, color: t.shadow };
    v.popup_shadow = egui::Shadow { offset: [0, 6], blur: 20, spread: 0, color: t.shadow };
    v.selection.bg_fill = t.accent;
    v.selection.stroke = Stroke::new(1.0, t.accent_text);
    v.slider_trailing_fill = true;
    v.handle_shape = egui::style::HandleShape::Circle;
    v.striped = false;

    let r = CornerRadius::same(t.radius_sm as u8);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = t.card;
    w.noninteractive.weak_bg_fill = t.card;
    w.noninteractive.bg_stroke = Stroke::new(1.0, t.separator);
    w.noninteractive.fg_stroke = Stroke::new(1.0, t.text_dim);
    w.noninteractive.corner_radius = r;
    for (wv, bg, stroke) in [
        (&mut w.inactive, t.field, t.field_border),
        (&mut w.hovered, t.hover, t.field_border),
        (&mut w.active, t.pressed, t.accent),
        (&mut w.open, t.hover, t.field_border),
    ] {
        wv.bg_fill = bg;
        wv.weak_bg_fill = bg;
        wv.bg_stroke = Stroke::new(1.0, stroke);
        wv.fg_stroke = Stroke::new(1.0, t.text);
        wv.corner_radius = r;
        wv.expansion = 0.0;
    }
    v
}

/// Applies both palettes so egui can follow the system appearance, then pins
/// the theme preference.
pub fn apply(ctx: &egui::Context, choice: ThemeChoice) {
    for (theme, tokens) in [(egui::Theme::Dark, Tokens::DARK), (egui::Theme::Light, Tokens::LIGHT)] {
        ctx.set_visuals_of(theme, visuals_for(&tokens));
        ctx.style_mut_of(theme, |s| {
            s.text_styles = [
                (TextStyle::Small, FontId::proportional(10.5)),
                (TextStyle::Body, FontId::proportional(12.5)),
                (TextStyle::Button, FontId::proportional(12.5)),
                (TextStyle::Heading, FontId::proportional(15.0)),
                (TextStyle::Monospace, FontId::monospace(12.0)),
            ]
            .into();
            s.spacing.item_spacing = egui::vec2(8.0, 6.0);
            s.spacing.button_padding = egui::vec2(10.0, 4.0);
            s.spacing.interact_size = egui::vec2(24.0, 24.0);
            s.spacing.slider_width = 150.0;
            s.spacing.combo_width = 120.0;
            s.spacing.menu_margin = egui::Margin::same(6);
            s.spacing.window_margin = egui::Margin::same(16);
            s.spacing.icon_width = 14.0;
            s.spacing.scroll = ScrollStyle::thin();
            s.spacing.tooltip_width = 280.0;
            s.visuals.indent_has_left_vline = false;
            s.interaction.tooltip_delay = 0.35;
        });
    }
    ctx.set_theme(match choice {
        ThemeChoice::System => egui::ThemePreference::System,
        ThemeChoice::Dark => egui::ThemePreference::Dark,
        ThemeChoice::Light => egui::ThemePreference::Light,
    });
}
