//! Look and feel: neutral greys plus the system accent, or monochrome without one. The only fixed
//! colours are the safety levels, because they carry meaning: green safe, blue "use a tool",
//! orange "check first", red "don't delete", grey "not sure".

use crate::advice::Level;
use crate::system_accent;
use eframe::egui::{self, Color32, CornerRadius, Stroke, Theme};

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color32,
    pub card: Color32,
    pub card_stroke: Color32,
    pub text: Color32,
    pub weak: Color32,
    pub accent: Color32,
    pub track: Color32,
}

pub const DARK: Palette = Palette {
    bg: Color32::from_gray(0x17),
    card: Color32::from_gray(0x20),
    card_stroke: Color32::from_gray(0x30),
    text: Color32::from_gray(0xe8),
    weak: Color32::from_gray(0xa0),
    accent: Color32::from_gray(0xe6),
    track: Color32::from_gray(0x2e),
};

pub const LIGHT: Palette = Palette {
    bg: Color32::from_gray(0xf4),
    card: Color32::WHITE,
    card_stroke: Color32::from_gray(0xe2),
    text: Color32::from_gray(0x22),
    weak: Color32::from_gray(0x68),
    accent: Color32::from_gray(0x1f),
    track: Color32::from_gray(0xeb),
};

fn with_accent(base: Palette, dark: bool) -> Palette {
    match system_accent::get() {
        Some(c) => Palette { accent: system_accent::readable(c, dark), ..base },
        None => base,
    }
}

pub fn palette(ui: &egui::Ui) -> Palette {
    if ui.visuals().dark_mode { with_accent(DARK, true) } else { with_accent(LIGHT, false) }
}

/// The colour that stands for a safety level, readable as text on the theme's background.
pub fn level_color(level: Level, dark: bool) -> Color32 {
    match (level, dark) {
        (Level::Safe, true) => Color32::from_rgb(0x5c, 0xc4, 0x6a),
        (Level::Safe, false) => Color32::from_rgb(0x1e, 0x7d, 0x32),
        (Level::Tool, true) => Color32::from_rgb(0x64, 0xa8, 0xf0),
        (Level::Tool, false) => Color32::from_rgb(0x15, 0x62, 0xb8),
        (Level::Review, true) => Color32::from_rgb(0xf0, 0x9a, 0x3c),
        (Level::Review, false) => Color32::from_rgb(0xb0, 0x58, 0x00),
        (Level::Keep, true) => Color32::from_rgb(0xec, 0x64, 0x5e),
        (Level::Keep, false) => Color32::from_rgb(0xc0, 0x26, 0x24),
        (Level::Unknown, true) => Color32::from_gray(0x9a),
        (Level::Unknown, false) => Color32::from_gray(0x70),
    }
}

/// A calmer version of the level colour for large areas (the treemap tiles).
pub fn level_fill(level: Level, dark: bool) -> Color32 {
    let c = level_color(level, dark);
    let bg = if dark { Color32::from_gray(0x20) } else { Color32::WHITE };
    let t = if level == Level::Unknown {
        0.30
    } else if dark {
        0.55
    } else {
        0.45
    };
    let mix = |a: u8, b: u8| (f32::from(b) + (f32::from(a) - f32::from(b)) * t).round() as u8;
    Color32::from_rgb(mix(c.r(), bg.r()), mix(c.g(), bg.g()), mix(c.b(), bg.b()))
}

/// Restyles the widgets if the system accent has changed since the last frame.
pub fn refresh(ctx: &egui::Context, last: &mut Option<Color32>) {
    let now = system_accent::get();
    if now != *last {
        *last = now;
        apply(ctx);
    }
}

pub fn apply(ctx: &egui::Context) {
    ctx.all_styles_mut(|style| {
        for (ts, font) in style.text_styles.iter_mut() {
            font.size = match ts {
                egui::TextStyle::Heading => 20.0,
                egui::TextStyle::Small => 11.5,
                egui::TextStyle::Monospace => 13.0,
                _ => 14.0,
            };
        }
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
        style.spacing.interact_size.y = 26.0;
    });
    for (theme, p) in [(Theme::Dark, with_accent(DARK, true)), (Theme::Light, with_accent(LIGHT, false))] {
        let dark = theme == Theme::Dark;
        ctx.style_mut_of(theme, |style| {
            let v = &mut style.visuals;
            v.panel_fill = p.bg;
            v.window_fill = p.card;
            v.extreme_bg_color = if dark { Color32::from_gray(0x12) } else { Color32::WHITE };
            v.faint_bg_color = if dark { Color32::from_gray(0x1d) } else { Color32::from_gray(0xf8) };
            v.override_text_color = Some(p.text);
            v.weak_text_color = Some(p.weak);
            v.hyperlink_color = p.accent;
            v.selection.bg_fill = p.accent.gamma_multiply(if dark { 0.40 } else { 0.22 });
            v.selection.stroke = Stroke::new(1.0, p.text);
            v.window_stroke = Stroke::new(1.0, p.card_stroke);
            v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.card_stroke);
            let r = CornerRadius::same(6);
            for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
                w.corner_radius = r;
            }
            v.widgets.inactive.weak_bg_fill = p.track;
            v.widgets.inactive.bg_fill = p.track;
            v.widgets.inactive.bg_stroke = Stroke::new(1.0, p.card_stroke);
            v.widgets.hovered.weak_bg_fill = p.accent.gamma_multiply(0.25);
            v.widgets.hovered.bg_stroke = Stroke::new(1.0, p.accent.gamma_multiply(0.7));
            v.widgets.active.weak_bg_fill = p.accent.gamma_multiply(0.4);
            v.window_corner_radius = CornerRadius::same(10);
            v.menu_corner_radius = CornerRadius::same(8);
        });
    }
}

/// A rounded card with the theme's surface colour.
pub fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
    let p = palette(ui);
    egui::Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.card_stroke)).corner_radius(10.0).inner_margin(egui::Margin::same(14)).show(ui, add)
}

/// A small coloured pill with the level's name, always the same width so lists line up. A faint
/// one is advice inherited from a folder above, so the items with their own advice stand out.
pub fn badge(ui: &mut egui::Ui, level: Level, short: bool, faint: bool) -> egui::Response {
    let dark = ui.visuals().dark_mode;
    let c = level_color(level, dark);
    let c = if faint { c.gamma_multiply(0.45) } else { c };
    let text = if short { level.short() } else { level.label() };
    let font = egui::FontId::proportional(if short { 11.5 } else { 12.5 });
    let width = if short { 46.0 } else { 118.0 };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, 20.0), egui::Sense::hover());
    if level != Level::Unknown || !short {
        ui.painter().rect(
            rect,
            10.0,
            c.gamma_multiply(if dark { 0.18 } else { 0.12 }),
            Stroke::new(1.0, c.gamma_multiply(0.8)),
            egui::StrokeKind::Inside,
        );
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, text, font, c);
    }
    resp
}

/// Black or white, whichever reads better on `bg`.
pub fn text_on(bg: Color32) -> Color32 {
    let l = 0.2126 * f32::from(bg.r()) + 0.7152 * f32::from(bg.g()) + 0.0722 * f32::from(bg.b());
    if l > 150.0 { Color32::from_black_alpha(220) } else { Color32::WHITE }
}
