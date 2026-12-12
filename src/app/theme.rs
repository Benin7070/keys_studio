//! Design tokens and global egui style for Keys Studio. egui 0.38.
use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle, Theme, vec2};

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

// Surfaces, darkest to lightest
pub const BG: Color32 = rgb(0x0B0C0E);
pub const DOCK: Color32 = rgb(0x0F1114);
pub const PANEL: Color32 = rgb(0x111316);
pub const CARD: Color32 = rgb(0x15181D);
pub const CONTROL: Color32 = rgb(0x171A1F);
pub const SELECTED: Color32 = rgb(0x272C36);
pub const LINE: Color32 = rgb(0x23272F);
pub const LINE_STRONG: Color32 = rgb(0x2A2F39);
pub const BORDER_HOVER: Color32 = rgb(0x454D5C);

// Text
pub const TEXT: Color32 = rgb(0xECEEF2);
pub const TEXT_2: Color32 = rgb(0xC3C9D4);
pub const MUTED: Color32 = rgb(0x98A0AE);
pub const LABEL: Color32 = rgb(0x858D9B);

// Signals. The chrome stays neutral; colour belongs to the keys.
pub const LIVE: Color32 = rgb(0x5EE0B5);
pub const POWER_ON: Color32 = rgb(0x1FA87F);
pub const INFO: Color32 = rgb(0x3FD0F5);
pub const PREVIEW: Color32 = rgb(0x6FB6FF);
pub const SCANNING: Color32 = rgb(0xFFB03A);
pub const WARN_TEXT: Color32 = rgb(0xF0C382);
pub const WARN_FILL: Color32 = rgb(0x231C11);
pub const WARN_LINE: Color32 = rgb(0x5A4626);
pub const ERROR: Color32 = rgb(0xFF7A70);
pub const BASS: Color32 = rgb(0xFFB03A);
pub const MID: Color32 = rgb(0x3FD0F5);
pub const HIGH: Color32 = rgb(0xF26BC0);

// Keyboard
pub const CHASSIS: Color32 = rgb(0x15171C);
pub const CHASSIS_LINE: Color32 = rgb(0x2C313B);
pub const KEYWELL: Color32 = rgb(0x08090B);
pub const KEY: Color32 = rgb(0x1B1E25);
pub const KEY_LINE: Color32 = rgb(0x2F343F);
pub const LEGEND: Color32 = rgb(0xAEB5C2);
pub const KNOB_RING: Color32 = rgb(0x485060);

pub const STATIC_PRESETS: [(&str, [u8; 3]); 6] = [
    ("Cyan", [0, 212, 255]),
    ("Solar Orange", [255, 96, 0]),
    ("Magenta", [255, 50, 175]),
    ("Emerald", [30, 235, 130]),
    ("Violet", [155, 90, 255]),
    ("Ice White", [240, 248, 255]),
];

pub const MULTI_PRESETS: [(&str, &[[u8; 3]]); 4] = [
    ("Butterfly Neon", &[[255, 175, 40], [0, 212, 255], [255, 50, 175]]),
    ("Cyberpunk", &[[255, 50, 175], [0, 212, 255], [160, 80, 255]]),
    ("Sunset", &[[255, 60, 40], [255, 150, 20], [255, 220, 80]]),
    ("Ocean", &[[0, 110, 255], [0, 225, 220], [80, 255, 180]]),
];

pub fn swatch(rgb_arr: [u8; 3]) -> Color32 {
    Color32::from_rgb(rgb_arr[0], rgb_arr[1], rgb_arr[2])
}

pub fn with_alpha(col: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), alpha)
}

pub fn mix_color(base: Color32, target: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgb(
        (f32::from(base.r()) + (f32::from(target.r()) - f32::from(base.r())) * t).round() as u8,
        (f32::from(base.g()) + (f32::from(target.g()) - f32::from(base.g())) * t).round() as u8,
        (f32::from(base.b()) + (f32::from(target.b()) - f32::from(base.b())) * t).round() as u8,
    )
}

pub const RADIUS_CONTROL: u8 = 8;
pub const RADIUS_CARD: u8 = 10;
pub const RADIUS_CHASSIS: u8 = 16;

/// Font family for headings. Always registered by `install`, so it never panics.
pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

/// Optional bundled fonts (static TTF files, loaded with `include_bytes!`).
#[derive(Default)]
pub struct Fonts {
    pub regular: Option<&'static [u8]>,
    pub semibold: Option<&'static [u8]>,
    pub mono: Option<&'static [u8]>,
}

fn install_fonts(ctx: &egui::Context, fonts: Fonts) {
    let mut defs = egui::FontDefinitions::default();
    let mut add = |name: &str, bytes: Option<&'static [u8]>, family: FontFamily| {
        let mut chain = defs
            .families
            .get(&family)
            .or_else(|| defs.families.get(&FontFamily::Proportional))
            .cloned()
            .unwrap_or_default();
        if let Some(bytes) = bytes {
            defs.font_data
                .insert(name.to_owned(), egui::FontData::from_static(bytes).into());
            chain.insert(0, name.to_owned());
        }
        defs.families.insert(family, chain);
    };
    add("ui", fonts.regular, FontFamily::Proportional);
    add("ui-semibold", fonts.semibold, semibold());
    add("ui-mono", fonts.mono, FontFamily::Monospace);
    ctx.set_fonts(defs);
}

/// Call once from the eframe creation context.
pub fn install(ctx: &egui::Context, fonts: Fonts) {
    install_fonts(ctx, fonts);
    ctx.set_theme(Theme::Dark);
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Small, FontId::new(11.0, FontFamily::Proportional)),
            (TextStyle::Body, FontId::new(12.5, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(12.0, FontFamily::Proportional)),
            (TextStyle::Heading, FontId::new(16.0, semibold())),
            (TextStyle::Monospace, FontId::new(11.0, FontFamily::Monospace)),
        ]
        .into();
        style.spacing.item_spacing = vec2(8.0, 8.0);
        style.spacing.button_padding = vec2(10.0, 5.0);
        style.spacing.interact_size.y = 28.0;

        let v = &mut style.visuals;
        v.panel_fill = PANEL;
        v.window_fill = CONTROL;
        v.extreme_bg_color = BG;
        v.faint_bg_color = CARD;
        v.window_stroke = Stroke::new(1.0, LINE_STRONG);
        v.selection.bg_fill = SELECTED;
        v.selection.stroke = Stroke::new(1.0, TEXT);

        let w = &mut v.widgets;
        for (state, fill, line, text) in [
            (&mut w.noninteractive, PANEL, LINE, TEXT_2),
            (&mut w.inactive, CONTROL, LINE_STRONG, TEXT),
            (&mut w.hovered, SELECTED, BORDER_HOVER, TEXT),
            (&mut w.active, SELECTED, LIVE, TEXT),
            (&mut w.open, SELECTED, BORDER_HOVER, TEXT),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::new(1.0, line);
            state.fg_stroke = Stroke::new(1.0, text);
            state.corner_radius = CornerRadius::same(RADIUS_CONTROL);
            state.expansion = 0.0;
        }
    });
}
