//! Colour palette and egui styling for the GUI.

use egui::{Color32, FontFamily, FontId, Shadow, Stroke, TextStyle, Theme, Visuals};

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub dark: bool,
    pub bg: Color32,
    pub sidebar: Color32,
    pub card: Color32,
    pub card_border: Color32,
    pub card_soft: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_soft: Color32,
    pub on_accent: Color32,
    pub success: Color32,
    pub danger: Color32,
    pub warning: Color32,
    pub input_bg: Color32,
    pub preview_bg: Color32,
}

pub fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            dark: true,
            bg: Color32::from_rgb(0x0F, 0x13, 0x19),
            sidebar: Color32::from_rgb(0x14, 0x1A, 0x22),
            card: Color32::from_rgb(0x1A, 0x20, 0x2A),
            card_border: Color32::from_rgb(0x2A, 0x33, 0x42),
            card_soft: Color32::from_rgb(0x22, 0x2A, 0x36),
            text: Color32::from_rgb(0xE9, 0xEE, 0xF5),
            muted: Color32::from_rgb(0x97, 0xA6, 0xBA),
            faint: Color32::from_rgb(0x64, 0x74, 0x8B),
            accent: Color32::from_rgb(0x5B, 0x8D, 0xEF),
            accent_hover: Color32::from_rgb(0x7A, 0xA5, 0xF6),
            accent_soft: Color32::from_rgba_unmultiplied(0x5B, 0x8D, 0xEF, 0x3A),
            on_accent: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            success: Color32::from_rgb(0x3D, 0xD1, 0x9B),
            danger: Color32::from_rgb(0xF4, 0x70, 0x66),
            warning: Color32::from_rgb(0xF0, 0xB4, 0x4F),
            input_bg: Color32::from_rgb(0x12, 0x18, 0x20),
            preview_bg: Color32::from_rgb(0x0A, 0x0D, 0x12),
        }
    } else {
        Palette {
            dark: false,
            bg: Color32::from_rgb(0xF2, 0xF4, 0xF8),
            sidebar: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            card: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            card_border: Color32::from_rgb(0xDF, 0xE5, 0xEE),
            card_soft: Color32::from_rgb(0xF1, 0xF4, 0xF9),
            text: Color32::from_rgb(0x17, 0x22, 0x33),
            muted: Color32::from_rgb(0x5C, 0x6B, 0x82),
            faint: Color32::from_rgb(0x8B, 0x98, 0xAC),
            accent: Color32::from_rgb(0x2F, 0x6B, 0xDF),
            accent_hover: Color32::from_rgb(0x4A, 0x82, 0xEE),
            accent_soft: Color32::from_rgba_unmultiplied(0x2F, 0x6B, 0xDF, 0x22),
            on_accent: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            success: Color32::from_rgb(0x15, 0x9B, 0x6C),
            danger: Color32::from_rgb(0xD6, 0x3F, 0x36),
            warning: Color32::from_rgb(0xC2, 0x82, 0x18),
            input_bg: Color32::from_rgb(0xF7, 0xF9, 0xFC),
            preview_bg: Color32::from_rgb(0x0D, 0x12, 0x19),
        }
    }
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let lerp = |x: u8, y: u8| -> u8 { (x as f32 + (y as f32 - x as f32) * t).round() as u8 };
    Color32::from_rgba_unmultiplied(
        lerp(a.r(), b.r()),
        lerp(a.g(), b.g()),
        lerp(a.b(), b.b()),
        lerp(a.a(), b.a()),
    )
}

fn visuals_for(p: &Palette) -> Visuals {
    let mut v = if p.dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    v.dark_mode = p.dark;
    v.override_text_color = Some(p.text);
    v.panel_fill = p.bg;
    v.window_fill = p.card;
    v.window_stroke = Stroke::new(1.0, p.card_border);
    v.window_corner_radius = 14.into();
    v.window_shadow = Shadow {
        offset: [0, 10],
        blur: 32,
        spread: 0,
        color: Color32::from_black_alpha(if p.dark { 90 } else { 36 }),
    };
    v.popup_shadow = Shadow {
        offset: [0, 6],
        blur: 20,
        spread: 0,
        color: Color32::from_black_alpha(if p.dark { 80 } else { 30 }),
    };
    v.menu_corner_radius = 10.into();
    v.extreme_bg_color = p.input_bg;
    v.faint_bg_color = p.card_soft;
    v.hyperlink_color = p.accent;
    v.warn_fg_color = p.warning;
    v.error_fg_color = p.danger;
    v.selection.bg_fill = p.accent_soft;
    v.selection.stroke = Stroke::new(1.0, p.accent);

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.card;
    w.noninteractive.weak_bg_fill = p.card;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.card_border);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    w.noninteractive.corner_radius = 8.into();

    let btn_fill = if p.dark {
        p.card_soft
    } else {
        Color32::from_rgb(0xF4, 0xF6, 0xFA)
    };
    w.inactive.bg_fill = btn_fill;
    w.inactive.weak_bg_fill = btn_fill;
    w.inactive.bg_stroke = Stroke::new(1.0, p.card_border);
    w.inactive.fg_stroke = Stroke::new(1.0, p.text);
    w.inactive.corner_radius = 8.into();

    w.hovered.bg_fill = mix(btn_fill, p.accent, 0.14);
    w.hovered.weak_bg_fill = mix(btn_fill, p.accent, 0.14);
    w.hovered.bg_stroke = Stroke::new(1.0, mix(p.card_border, p.accent, 0.55));
    w.hovered.fg_stroke = Stroke::new(1.0, p.text);
    w.hovered.corner_radius = 8.into();

    w.active.bg_fill = mix(btn_fill, p.accent, 0.28);
    w.active.weak_bg_fill = mix(btn_fill, p.accent, 0.28);
    w.active.bg_stroke = Stroke::new(1.0, p.accent);
    w.active.fg_stroke = Stroke::new(1.0, p.text);
    w.active.corner_radius = 8.into();

    w.open.bg_fill = btn_fill;
    w.open.weak_bg_fill = btn_fill;
    w.open.bg_stroke = Stroke::new(1.0, p.accent);
    w.open.fg_stroke = Stroke::new(1.0, p.text);
    w.open.corner_radius = 8.into();
    v
}

/// Install the palette and typography for both light and dark modes.
pub fn install(ctx: &egui::Context, p: &Palette) {
    let light = palette(false);
    let dark = palette(true);
    ctx.set_visuals_of(Theme::Light, visuals_for(&light));
    ctx.set_visuals_of(Theme::Dark, visuals_for(&dark));
    for theme in [Theme::Light, Theme::Dark] {
        let pal = if theme == Theme::Dark { &dark } else { &light };
        ctx.style_mut_of(theme, |style| {
            style.text_styles.clear();
            style.text_styles.insert(
                TextStyle::Small,
                FontId::new(12.0, FontFamily::Proportional),
            );
            style
                .text_styles
                .insert(TextStyle::Body, FontId::new(14.0, FontFamily::Proportional));
            style.text_styles.insert(
                TextStyle::Button,
                FontId::new(14.0, FontFamily::Proportional),
            );
            style.text_styles.insert(
                TextStyle::Heading,
                FontId::new(22.0, FontFamily::Proportional),
            );
            style.text_styles.insert(
                TextStyle::Monospace,
                FontId::new(13.0, FontFamily::Monospace),
            );
            style.spacing.item_spacing = egui::vec2(10.0, 8.0);
            style.spacing.button_padding = egui::vec2(12.0, 6.0);
            style.spacing.interact_size.y = 30.0;
            style.spacing.window_margin = egui::Margin::same(14);
            style.spacing.menu_margin = egui::Margin::same(6);
            style.spacing.combo_width = 160.0;
            if theme == Theme::Light {
                // Subtle hover text color maintained via visuals.
                let v = &mut style.visuals;
                v.window_fill = pal.card;
            }
        });
    }
    let preference = if p.dark {
        egui::ThemePreference::Dark
    } else {
        egui::ThemePreference::Light
    };
    ctx.set_theme(preference);
}
