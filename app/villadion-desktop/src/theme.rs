//! Theme palette and style helpers for the desktop UI.

use eframe::egui::{Color32, Context, Stroke, Visuals};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeChoice {
    Navy,
    Midnight,
    Graphite,
    Light,
}

impl ThemeChoice {
    pub fn from_settings(theme: &str, dark_theme: bool) -> Self {
        if !dark_theme {
            return ThemeChoice::Light;
        }
        match theme {
            "midnight" => ThemeChoice::Midnight,
            "graphite" => ThemeChoice::Graphite,
            _ => ThemeChoice::Navy,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub background: Color32,
    pub panel: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub danger: Color32,
    pub border: Color32,
}

pub fn palette(theme: ThemeChoice) -> Palette {
    match theme {
        ThemeChoice::Navy => Palette {
            background: Color32::from_rgb(10, 20, 38),
            panel: Color32::from_rgb(16, 30, 54),
            accent: Color32::from_rgb(64, 148, 255),
            accent_soft: Color32::from_rgb(30, 58, 102),
            text: Color32::from_rgb(232, 240, 252),
            muted: Color32::from_rgb(148, 168, 198),
            success: Color32::from_rgb(74, 200, 120),
            warning: Color32::from_rgb(240, 190, 70),
            danger: Color32::from_rgb(235, 90, 90),
            border: Color32::from_rgb(38, 58, 92),
        },
        ThemeChoice::Midnight => Palette {
            background: Color32::from_rgb(8, 8, 14),
            panel: Color32::from_rgb(18, 18, 28),
            accent: Color32::from_rgb(150, 120, 255),
            accent_soft: Color32::from_rgb(44, 36, 86),
            text: Color32::from_rgb(236, 234, 246),
            muted: Color32::from_rgb(156, 152, 180),
            success: Color32::from_rgb(86, 200, 140),
            warning: Color32::from_rgb(240, 190, 80),
            danger: Color32::from_rgb(240, 96, 110),
            border: Color32::from_rgb(42, 40, 66),
        },
        ThemeChoice::Graphite => Palette {
            background: Color32::from_rgb(24, 24, 26),
            panel: Color32::from_rgb(34, 34, 38),
            accent: Color32::from_rgb(0, 180, 170),
            accent_soft: Color32::from_rgb(28, 74, 74),
            text: Color32::from_rgb(238, 238, 238),
            muted: Color32::from_rgb(160, 160, 166),
            success: Color32::from_rgb(96, 196, 120),
            warning: Color32::from_rgb(232, 184, 76),
            danger: Color32::from_rgb(228, 96, 88),
            border: Color32::from_rgb(58, 58, 64),
        },
        ThemeChoice::Light => Palette {
            background: Color32::from_rgb(244, 246, 250),
            panel: Color32::from_rgb(255, 255, 255),
            accent: Color32::from_rgb(36, 108, 210),
            accent_soft: Color32::from_rgb(214, 228, 248),
            text: Color32::from_rgb(24, 32, 46),
            muted: Color32::from_rgb(98, 110, 130),
            success: Color32::from_rgb(30, 144, 76),
            warning: Color32::from_rgb(176, 122, 10),
            danger: Color32::from_rgb(196, 48, 48),
            border: Color32::from_rgb(208, 214, 226),
        },
    }
}

pub fn apply_theme(ctx: &Context, theme: ThemeChoice) -> Palette {
    let colors = palette(theme);
    let mut visuals = if theme == ThemeChoice::Light {
        Visuals::light()
    } else {
        Visuals::dark()
    };
    visuals.override_text_color = Some(colors.text);
    visuals.panel_fill = colors.panel;
    visuals.window_fill = colors.panel;
    visuals.extreme_bg_color = colors.background;
    visuals.faint_bg_color = colors.accent_soft.linear_multiply(0.35_f32);
    visuals.widgets.noninteractive.bg_fill = colors.panel;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, colors.border);
    visuals.widgets.inactive.bg_fill = colors.accent_soft.linear_multiply(0.55_f32);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, colors.border);
    visuals.widgets.hovered.bg_fill = colors.accent_soft;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, colors.accent);
    visuals.widgets.active.bg_fill = colors.accent;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, colors.accent);
    visuals.selection.bg_fill = colors.accent;
    visuals.selection.stroke = Stroke::new(1.0_f32, colors.text);
    visuals.window_stroke = Stroke::new(1.0_f32, colors.border);
    ctx.set_visuals(visuals);
    colors
}
