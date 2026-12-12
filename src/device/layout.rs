use std::sync::Arc;

use crate::device::hid_desc::HardwareLayoutProbe;
use crate::device::keyboard_id::KeyboardIdentity;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavCluster {
    None,
    RightColumn,
    FullIsland,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArrowCluster {
    None,
    Tucked,
    StandardIsland,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumpadCluster {
    None,
    Compact96,
    Standard,
}

/// Composable physical keyboard geometry specification inferred from hardware probes
/// or selected as a preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HardwareLayoutSpec {
    pub has_f_row: bool,
    pub compact_f_row: bool,
    pub nav_cluster: NavCluster,
    pub arrows: ArrowCluster,
    pub numpad: NumpadCluster,
    pub has_knob: bool,
    pub iso_enter: bool,
    pub mac_modifiers: bool,
}

impl HardwareLayoutSpec {
    pub fn from_preset(preset: LayoutPreset) -> Self {
        match preset {
            LayoutPreset::Compact75Knob => Self {
                has_f_row: true,
                compact_f_row: false,
                nav_cluster: NavCluster::RightColumn,
                arrows: ArrowCluster::Tucked,
                numpad: NumpadCluster::None,
                has_knob: true,
                iso_enter: false,
                mac_modifiers: false,
            },
            LayoutPreset::Compact60 => Self {
                has_f_row: false,
                compact_f_row: true,
                nav_cluster: NavCluster::None,
                arrows: ArrowCluster::None,
                numpad: NumpadCluster::None,
                has_knob: false,
                iso_enter: false,
                mac_modifiers: false,
            },
            LayoutPreset::Compact65 => Self {
                has_f_row: false,
                compact_f_row: true,
                nav_cluster: NavCluster::RightColumn,
                arrows: ArrowCluster::Tucked,
                numpad: NumpadCluster::None,
                has_knob: false,
                iso_enter: false,
                mac_modifiers: false,
            },
            LayoutPreset::Compact75 => Self {
                has_f_row: true,
                compact_f_row: true,
                nav_cluster: NavCluster::RightColumn,
                arrows: ArrowCluster::Tucked,
                numpad: NumpadCluster::None,
                has_knob: false,
                iso_enter: false,
                mac_modifiers: false,
            },
            LayoutPreset::Tkl80 => Self {
                has_f_row: true,
                compact_f_row: false,
                nav_cluster: NavCluster::FullIsland,
                arrows: ArrowCluster::StandardIsland,
                numpad: NumpadCluster::None,
                has_knob: false,
                iso_enter: false,
                mac_modifiers: false,
            },
            LayoutPreset::Compact96 => Self {
                has_f_row: true,
                compact_f_row: true,
                nav_cluster: NavCluster::None,
                arrows: ArrowCluster::Tucked,
                numpad: NumpadCluster::Compact96,
                has_knob: false,
                iso_enter: false,
                mac_modifiers: false,
            },
            LayoutPreset::FullSize100 => Self {
                has_f_row: true,
                compact_f_row: false,
                nav_cluster: NavCluster::FullIsland,
                arrows: ArrowCluster::StandardIsland,
                numpad: NumpadCluster::Standard,
                has_knob: false,
                iso_enter: false,
                mac_modifiers: false,
            },
        }
    }

    pub fn form_factor_badge(&self) -> String {
        let base = if !self.has_f_row {
            match (self.nav_cluster, self.arrows) {
                (NavCluster::None, ArrowCluster::None) => "60%",
                _ => "65%",
            }
        } else {
            match (self.nav_cluster, self.numpad) {
                (NavCluster::RightColumn, NumpadCluster::None) => "75%",
                (NavCluster::FullIsland, NumpadCluster::None) => "80% TKL",
                (_, NumpadCluster::Compact96) => "96% Compact",
                (_, NumpadCluster::Standard) => "100% Full",
                (NavCluster::None, NumpadCluster::None) => "75% Compact",
            }
        };
        let mut tags = vec![base];
        if self.has_knob {
            tags.push("+Knob");
        }
        if self.iso_enter {
            tags.push("ISO");
        }
        if self.mac_modifiers {
            tags.push("Mac");
        }
        tags.join(" ")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutPreset {
    Compact75Knob,
    Compact60,
    Compact65,
    Compact75,
    Tkl80,
    Compact96,
    FullSize100,
}

impl LayoutPreset {
    pub const ALL: [Self; 7] = [
        Self::Compact75Knob,
        Self::Compact60,
        Self::Compact65,
        Self::Compact75,
        Self::Tkl80,
        Self::Compact96,
        Self::FullSize100,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Compact75Knob => "75% + Knob",
            Self::Compact60 => "60% Compact",
            Self::Compact65 => "65% + Arrows",
            Self::Compact75 => "75% Exploded",
            Self::Tkl80 => "80% TKL",
            Self::Compact96 => "96% / 1800 Compact",
            Self::FullSize100 => "100% Full-Size",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KnobDef {
    pub center_u: (f32, f32),
    pub radius_u: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct KeyDef {
    pub label: &'static str,
    pub sub_label: Option<&'static str>,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Firmware LED matrix slot index in `0..128`.
    pub led_index: usize,
}

impl KeyDef {
    pub fn center(&self) -> (f32, f32) {
        (self.x + self.w * 0.5, self.y + self.h * 0.5)
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }

    /// Shortest Euclidean distance from point `(px, py)` to this key's rectangle.
    /// Zero when `(px, py)` is anywhere inside the key.
    pub fn distance_to_rect(&self, px: f32, py: f32) -> f32 {
        let dx = if px < self.x {
            self.x - px
        } else if px > self.x + self.w {
            px - (self.x + self.w)
        } else {
            0.0
        };
        let dy = if py < self.y {
            self.y - py
        } else if py > self.y + self.h {
            py - (self.y + self.h)
        } else {
            0.0
        };
        (dx * dx + dy * dy).sqrt()
    }
}

#[derive(Debug, Clone)]
pub struct KeyboardLayout {
    pub name: String,
    pub spec: HardwareLayoutSpec,
    pub detection_reason: String,
    pub width_u: f32,
    pub height_u: f32,
    pub visual_center_u: (f32, f32),
    pub half_extents_u: (f32, f32),
    pub knob: Option<KnobDef>,
    pub keys: Vec<KeyDef>,
}

pub fn default_keyboard_layout() -> Arc<KeyboardLayout> {
    synthesize_layout(
        HardwareLayoutSpec::from_preset(LayoutPreset::Tkl80),
        "Standard TKL 80%".to_string(),
        "Default universal keyboard canvas (awaiting device scan)".to_string(),
    )
}

pub fn evision_75_layout() -> Arc<KeyboardLayout> {
    Arc::new(KeyboardLayout {
        name: "EVision V2 75% RGB".to_string(),
        spec: HardwareLayoutSpec::from_preset(LayoutPreset::Compact75Knob),
        detection_reason: "Matched EVision V2 (320F:5055) 75% LED matrix (79 keys + knob)"
            .to_string(),
        width_u: 16.20,
        height_u: 6.25,
        visual_center_u: (7.45, 3.25),
        half_extents_u: (7.85, 3.15),
        knob: Some(KnobDef {
            center_u: (15.70, 0.50),
            radius_u: 0.46,
        }),
        keys: EVISION_75_KEYS.to_vec(),
    })
}

/// Automatically infers physical keyboard geometry from HID Report Descriptor usages,
/// Linux sysfs key bitmasks, DMI host descriptors, and firmware capability `map_size`,
/// then procedurally synthesizes a matching layout on the fly for any discovered keyboard.
pub fn auto_find_and_synthesize_layout(
    identity: &KeyboardIdentity,
    probe: &HardwareLayoutProbe,
    hid_map_size: Option<usize>,
) -> Arc<KeyboardLayout> {
    if identity
        .known_model()
        .is_some_and(|m| m.preset == LayoutPreset::Compact75Knob)
    {
        return evision_75_layout();
    }

    let combined = format!(
        "{} {} {}",
        identity.manufacturer.as_deref().unwrap_or(""),
        identity.product.as_deref().unwrap_or(""),
        probe.dmi_chassis_hint.as_deref().unwrap_or("")
    )
    .to_ascii_lowercase();

    let mut signals: Vec<&'static str> = Vec::new();
    let mac_modifiers = combined.contains("apple") || combined.contains("macbook");
    if mac_modifiers {
        signals.push("Mac Modifiers");
    }

    let iso_enter = probe.has_iso_key || combined.contains(" iso") || combined.contains("(iso");
    if iso_enter {
        signals.push("ISO Layout");
    }

    let has_knob = probe.has_consumer_dial
        || combined.contains("knob")
        || combined.contains("dial")
        || combined.contains("encoder")
        || combined.contains("rotary");
    if has_knob {
        signals.push("Rotary Knob");
    }

    // Determine F-Row presence
    let has_f_row = if combined.contains("60%") || combined.contains("65%") || combined.contains("68") || combined.contains("61") {
        signals.push("Name Compact (No F-Row)");
        false
    } else if probe.parsed_hid_descriptor {
        if probe.has_f_row {
            signals.push("HID F-Row (0x3A..45)");
        }
        probe.has_f_row
    } else if probe.parsed_sysfs_keymap {
        if probe.has_f_row {
            signals.push("Keymap F-Row");
        }
        probe.has_f_row
    } else {
        true
    };

    // Determine Numpad presence (careful with AT PS/2 laptops whose i8042 driver registers KP bits universally)
    let has_numpad = if combined.contains("60%")
        || combined.contains("65%")
        || combined.contains("75%")
        || combined.contains("tkl")
        || combined.contains("80%")
        || combined.contains("tenkeyless")
        || combined.contains("ultrabook")
    {
        false
    } else if combined.contains("96%")
        || combined.contains("98")
        || combined.contains("1800")
        || combined.contains("100%")
        || combined.contains("104")
        || combined.contains("full")
        || combined.contains("numpad")
    {
        signals.push("Chassis/Name Numpad");
        true
    } else if probe.is_laptop_internal {
        let laptop_with_numpad = combined.contains("15")
            || combined.contains("16")
            || combined.contains("17")
            || combined.contains("victus")
            || combined.contains("legion")
            || combined.contains("nitro")
            || combined.contains("predator")
            || combined.contains("workstation");
        if laptop_with_numpad {
            signals.push("Laptop 15-17\" Chassis Numpad");
        }
        laptop_with_numpad
    } else if probe.parsed_hid_descriptor {
        if probe.has_numpad {
            signals.push("HID Numpad (0x53..63)");
        }
        probe.has_numpad
    } else if let Some(map_sz) = hid_map_size {
        map_sz > 96
    } else {
        true
    };

    // Determine Nav Island & Arrows
    let arrows = if (!has_f_row && combined.contains("60%"))
        || (probe.parsed_hid_descriptor && !probe.has_arrows)
    {
        ArrowCluster::None
    } else if !has_f_row || has_knob || probe.is_laptop_internal || combined.contains("75%") || combined.contains("96%") {
        if probe.has_arrows {
            signals.push("Tucked Arrows");
        }
        ArrowCluster::Tucked
    } else if probe.has_print_scr_pause && probe.has_nav_cluster && !combined.contains("compact") {
        signals.push("Full Nav + Arrow Island");
        ArrowCluster::StandardIsland
    } else {
        ArrowCluster::Tucked
    };

    let nav_cluster = if has_numpad {
        if probe.is_laptop_internal || combined.contains("96%") || combined.contains("1800") {
            NavCluster::None
        } else {
            NavCluster::FullIsland
        }
    } else if arrows == ArrowCluster::None {
        NavCluster::None
    } else if arrows == ArrowCluster::StandardIsland && probe.has_nav_cluster {
        NavCluster::FullIsland
    } else {
        NavCluster::RightColumn
    };

    let numpad = if !has_numpad {
        NumpadCluster::None
    } else if nav_cluster == NavCluster::None {
        NumpadCluster::Compact96
    } else {
        NumpadCluster::Standard
    };

    let compact_f_row = has_f_row
        && (numpad == NumpadCluster::Compact96
            || (nav_cluster == NavCluster::RightColumn && !has_knob));

    let spec = HardwareLayoutSpec {
        has_f_row,
        compact_f_row,
        nav_cluster,
        arrows,
        numpad,
        has_knob,
        iso_enter,
        mac_modifiers,
    };

    let source_prefix = match (probe.parsed_hid_descriptor, probe.parsed_sysfs_keymap) {
        (true, true) => "HID Descriptor + Sysfs Keymap",
        (true, false) => "HID Report Descriptor",
        (false, true) => "Sysfs Keymap + DMI",
        (false, false) => "Device Descriptor + Matrix",
    };

    let reason = if signals.is_empty() {
        format!("{source_prefix} -> {}", spec.form_factor_badge())
    } else {
        format!(
            "{source_prefix} ({}) -> {}",
            signals.join(" · "),
            spec.form_factor_badge()
        )
    };

    synthesize_layout(spec, format!("Auto · {}", spec.form_factor_badge()), reason)
}

/// Procedurally builds a non-overlapping `KeyboardLayout` with exact coordinates,
/// visual centers, and valid firmware LED indices (`< 128`) from any `HardwareLayoutSpec`.
pub fn synthesize_layout(
    spec: HardwareLayoutSpec,
    name: String,
    detection_reason: String,
) -> Arc<KeyboardLayout> {
    let mut keys = Vec::with_capacity(108);
    let mut next_led = 0usize;
    let mut push_key = |label: &'static str,
                        sub_label: Option<&'static str>,
                        x: f32,
                        y: f32,
                        w: f32,
                        h: f32| {
        let led_index = next_led.min(127);
        next_led += 1;
        keys.push(KeyDef {
            label,
            sub_label,
            x,
            y,
            w,
            h,
            led_index,
        });
    };

    let main_y0 = if spec.has_f_row {
        if spec.compact_f_row { 1.00 } else { 1.25 }
    } else {
        0.00
    };

    let right_col_x = 15.20;
    let island_x = 15.25;
    let numpad_x = match (spec.nav_cluster, spec.numpad) {
        (NavCluster::FullIsland, _) => 18.50,
        (NavCluster::RightColumn, _) => 16.40,
        (NavCluster::None, NumpadCluster::Compact96) => 15.25,
        (NavCluster::None, _) => 15.25,
    };

    let mut max_w = 15.00f32;
    let mut knob: Option<KnobDef> = None;

    // 1) Optional Function Row (y = 0.00)
    if spec.has_f_row {
        if spec.nav_cluster == NavCluster::FullIsland {
            push_key("Esc", None, 0.00, 0.00, 1.00, 1.00);
            for (i, lbl) in ["F1", "F2", "F3", "F4"].iter().enumerate() {
                push_key(lbl, None, 2.00 + i as f32, 0.00, 1.00, 1.00);
            }
            for (i, lbl) in ["F5", "F6", "F7", "F8"].iter().enumerate() {
                push_key(lbl, None, 6.50 + i as f32, 0.00, 1.00, 1.00);
            }
            for (i, lbl) in ["F9", "F10", "F11", "F12"].iter().enumerate() {
                push_key(lbl, None, 11.00 + i as f32, 0.00, 1.00, 1.00);
            }
            push_key("PrtSc", None, island_x, 0.00, 1.00, 1.00);
            push_key("ScrLk", None, island_x + 1.00, 0.00, 1.00, 1.00);
            push_key("Pause", None, island_x + 2.00, 0.00, 1.00, 1.00);
            max_w = max_w.max(island_x + 3.00);
        } else {
            push_key("Esc", None, 0.00, 0.00, 1.00, 1.00);
            let f_gap = if spec.compact_f_row { 1.00 } else { 1.50 };
            let mut x = f_gap;
            for (i, lbl) in [
                "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12",
            ]
            .iter()
            .enumerate()
            {
                if i > 0 && i % 4 == 0 && !spec.compact_f_row {
                    x += 0.25;
                }
                push_key(lbl, None, x, 0.00, 1.00, 1.00);
                x += 1.00;
            }
            push_key("Del", None, x, 0.00, 1.00, 1.00);
            max_w = max_w.max(x + 1.00);
        }

        if spec.has_knob {
            let kx = if spec.numpad != NumpadCluster::None {
                numpad_x + 3.50
            } else if spec.nav_cluster == NavCluster::FullIsland {
                island_x + 3.70
            } else {
                right_col_x + 0.50
            };
            if kx > max_w || spec.nav_cluster == NavCluster::RightColumn {
                knob = Some(KnobDef {
                    center_u: (kx, 0.50),
                    radius_u: 0.45,
                });
                max_w = max_w.max(kx + 0.50);
            }
        }
    }

    // 2) Main 5 Rows (Number Row, Top Alpha, Home Row, Shift Row, Mod Row)
    // Number Row (y = main_y0)
    let num_keys: [(&'static str, &'static str); 13] = [
        ("`", "~"), ("1", "!"), ("2", "@"), ("3", "#"), ("4", "$"),
        ("5", "%"), ("6", "^"), ("7", "&"), ("8", "*"), ("9", "("),
        ("0", ")"), ("-", "_"), ("=", "+"),
    ];
    for (i, &(lbl, sub)) in num_keys.iter().enumerate() {
        push_key(lbl, Some(sub), i as f32, main_y0, 1.00, 1.00);
    }
    push_key("Backspace", None, 13.00, main_y0, 2.00, 1.00);

    // Top Alpha Row (y = main_y0 + 1.0)
    let y2 = main_y0 + 1.00;
    push_key("Tab", None, 0.00, y2, 1.50, 1.00);
    for (i, lbl) in ["Q", "W", "E", "R", "T", "Y", "U", "I", "O", "P"]
        .iter()
        .enumerate()
    {
        push_key(lbl, None, 1.50 + i as f32, y2, 1.00, 1.00);
    }
    push_key("[", Some("{"), 11.50, y2, 1.00, 1.00);
    push_key("]", Some("}"), 12.50, y2, 1.00, 1.00);
    if spec.iso_enter {
        push_key("Enter", None, 13.50, y2, 1.50, 2.00);
    } else {
        push_key("\\", Some("|"), 13.50, y2, 1.50, 1.00);
    }

    // Home Row (y = main_y0 + 2.0)
    let y3 = main_y0 + 2.00;
    push_key("Caps", None, 0.00, y3, 1.75, 1.00);
    for (i, lbl) in ["A", "S", "D", "F", "G", "H", "J", "K", "L"]
        .iter()
        .enumerate()
    {
        push_key(lbl, None, 1.75 + i as f32, y3, 1.00, 1.00);
    }
    push_key(";", Some(":"), 10.75, y3, 1.00, 1.00);
    push_key("'", Some("\""), 11.75, y3, 1.00, 1.00);
    if spec.iso_enter {
        push_key("#", Some("~"), 12.75, y3, 0.75, 1.00);
    } else {
        push_key("Enter", None, 12.75, y3, 2.25, 1.00);
    }

    // Shift Row (y = main_y0 + 3.0)
    let y4 = main_y0 + 3.00;
    let mut sx = 0.00;
    if spec.iso_enter {
        push_key("Shift", None, sx, y4, 1.25, 1.00);
        sx += 1.25;
        push_key("\\", Some("|"), sx, y4, 1.00, 1.00);
        sx += 1.00;
    } else {
        push_key("Shift", None, sx, y4, 2.25, 1.00);
        sx += 2.25;
    }
    for (lbl, sub) in [
        ("Z", None), ("X", None), ("C", None), ("V", None), ("B", None),
        ("N", None), ("M", None), (",", Some("<")), (".", Some(">")), ("/", Some("?")),
    ] {
        push_key(lbl, sub, sx, y4, 1.00, 1.00);
        sx += 1.00;
    }
    if spec.arrows == ArrowCluster::Tucked {
        push_key("Shift", None, 12.25, y4, 1.75, 1.00);
        push_key("▲", None, 14.20, y4, 1.00, 1.00);
        max_w = max_w.max(15.20);
    } else {
        push_key("Shift", None, 12.25, y4, 2.75, 1.00);
    }

    // Bottom Mod Row (y = main_y0 + 4.0)
    let y5 = main_y0 + 4.00;
    let (os_lbl, alt_lbl) = if spec.mac_modifiers {
        ("Opt", "Cmd")
    } else {
        ("Win", "Alt")
    };
    push_key("Ctrl", None, 0.00, y5, 1.25, 1.00);
    push_key(os_lbl, None, 1.25, y5, 1.25, 1.00);
    push_key(alt_lbl, None, 2.50, y5, 1.25, 1.00);
    push_key("Space", None, 3.75, y5, 6.25, 1.00);
    if spec.arrows == ArrowCluster::Tucked {
        push_key(alt_lbl, None, 10.00, y5, 1.25, 1.00);
        push_key("Fn", None, 11.25, y5, 1.25, 1.00);
        push_key("◀", None, 13.20, y5, 1.00, 1.00);
        push_key("▼", None, 14.20, y5, 1.00, 1.00);
        push_key("▶", None, 15.20, y5, 1.00, 1.00);
        max_w = max_w.max(16.20);
    } else {
        push_key(alt_lbl, None, 10.00, y5, 1.25, 1.00);
        push_key("Fn", None, 11.25, y5, 1.25, 1.00);
        push_key("Menu", None, 12.50, y5, 1.25, 1.00);
        push_key("Ctrl", None, 13.75, y5, 1.25, 1.00);
    }

    // 3) Navigation Cluster
    match spec.nav_cluster {
        NavCluster::None => {}
        NavCluster::RightColumn => {
            if !spec.has_f_row {
                push_key("Del", None, right_col_x, main_y0, 1.00, 1.00);
            }
            push_key("Home", None, right_col_x, y2, 1.00, 1.00);
            push_key("PgUp", None, right_col_x, y3, 1.00, 1.00);
            push_key("PgDn", None, right_col_x, y4, 1.00, 1.00);
            max_w = max_w.max(right_col_x + 1.00);
        }
        NavCluster::FullIsland => {
            push_key("Ins", None, island_x, main_y0, 1.00, 1.00);
            push_key("Home", None, island_x + 1.00, main_y0, 1.00, 1.00);
            push_key("PgUp", None, island_x + 2.00, main_y0, 1.00, 1.00);
            push_key("Del", None, island_x, y2, 1.00, 1.00);
            push_key("End", None, island_x + 1.00, y2, 1.00, 1.00);
            push_key("PgDn", None, island_x + 2.00, y2, 1.00, 1.00);
            if spec.arrows == ArrowCluster::StandardIsland {
                push_key("▲", None, island_x + 1.00, y4, 1.00, 1.00);
                push_key("◀", None, island_x, y5, 1.00, 1.00);
                push_key("▼", None, island_x + 1.00, y5, 1.00, 1.00);
                push_key("▶", None, island_x + 2.00, y5, 1.00, 1.00);
            }
            max_w = max_w.max(island_x + 3.00);
        }
    }

    // 4) Optional Numpad Cluster
    if spec.numpad != NumpadCluster::None {
        let nx = numpad_x.max(max_w + 0.20);
        if spec.nav_cluster == NavCluster::None && spec.has_f_row {
            // Compact 96% top strip above numpad
            push_key("Prt", None, nx, 0.00, 1.00, 1.00);
            push_key("Home", None, nx + 1.00, 0.00, 1.00, 1.00);
            push_key("PgUp", None, nx + 2.00, 0.00, 1.00, 1.00);
            push_key("PgDn", None, nx + 3.00, 0.00, 1.00, 1.00);
        }
        push_key("Num", None, nx, main_y0, 1.00, 1.00);
        push_key("/", None, nx + 1.00, main_y0, 1.00, 1.00);
        push_key("*", None, nx + 2.00, main_y0, 1.00, 1.00);
        push_key("-", None, nx + 3.00, main_y0, 1.00, 1.00);

        push_key("7", None, nx, y2, 1.00, 1.00);
        push_key("8", None, nx + 1.00, y2, 1.00, 1.00);
        push_key("9", None, nx + 2.00, y2, 1.00, 1.00);
        push_key("+", None, nx + 3.00, y2, 1.00, 2.00);

        push_key("4", None, nx, y3, 1.00, 1.00);
        push_key("5", None, nx + 1.00, y3, 1.00, 1.00);
        push_key("6", None, nx + 2.00, y3, 1.00, 1.00);

        push_key("1", None, nx, y4, 1.00, 1.00);
        push_key("2", None, nx + 1.00, y4, 1.00, 1.00);
        push_key("3", None, nx + 2.00, y4, 1.00, 1.00);
        push_key("Ent", None, nx + 3.00, y4, 1.00, 2.00);

        push_key("0", None, nx, y5, 2.00, 1.00);
        push_key(".", None, nx + 2.00, y5, 1.00, 1.00);
        max_w = max_w.max(nx + 4.00);
    }

    let height_u = y5 + 1.00;
    let visual_center_u = (max_w * 0.48, main_y0 + 2.25);
    let half_extents_u = ((max_w * 0.5).max(1.0), (height_u * 0.5).max(1.0));

    Arc::new(KeyboardLayout {
        name,
        spec,
        detection_reason,
        width_u: max_w,
        height_u,
        visual_center_u,
        half_extents_u,
        knob,
        keys,
    })
}

const fn key(label: &'static str, x: f32, y: f32, w: f32, led_index: usize) -> KeyDef {
    KeyDef {
        label,
        sub_label: None,
        x,
        y,
        w,
        h: 1.0,
        led_index,
    }
}

const fn key_sub(
    label: &'static str,
    sub_label: &'static str,
    x: f32,
    y: f32,
    w: f32,
    led_index: usize,
) -> KeyDef {
    KeyDef {
        label,
        sub_label: Some(sub_label),
        x,
        y,
        w,
        h: 1.0,
        led_index,
    }
}

/// Complete 79-key firmware-mapped layout for 75% + knob EVision V2 keyboards (USB 320F:5055).
/// LED indices match OpenRGB's `evisionv2_75_map` (`0x5055`).
pub const EVISION_75_KEYS: [KeyDef; 79] = [
    // Row 0: Function row (14 keys)
    key("Esc", 0.00, 0.00, 1.00, 0),
    key("F1", 1.50, 0.00, 1.00, 8),
    key("F2", 2.50, 0.00, 1.00, 16),
    key("F3", 3.50, 0.00, 1.00, 24),
    key("F4", 4.50, 0.00, 1.00, 32),
    key("F5", 5.75, 0.00, 1.00, 40),
    key("F6", 6.75, 0.00, 1.00, 48),
    key("F7", 7.75, 0.00, 1.00, 56),
    key("F8", 8.75, 0.00, 1.00, 64),
    key("F9", 10.00, 0.00, 1.00, 72),
    key("F10", 11.00, 0.00, 1.00, 80),
    key("F11", 12.00, 0.00, 1.00, 88),
    key("F12", 13.00, 0.00, 1.00, 96),
    key("Del", 14.00, 0.00, 1.00, 104),
    // Row 1: Number row (14 keys)
    key_sub("`", "~", 0.00, 1.25, 1.00, 1),
    key_sub("1", "!", 1.00, 1.25, 1.00, 9),
    key_sub("2", "@", 2.00, 1.25, 1.00, 17),
    key_sub("3", "#", 3.00, 1.25, 1.00, 25),
    key_sub("4", "$", 4.00, 1.25, 1.00, 33),
    key_sub("5", "%", 5.00, 1.25, 1.00, 41),
    key_sub("6", "^", 6.00, 1.25, 1.00, 49),
    key_sub("7", "&", 7.00, 1.25, 1.00, 57),
    key_sub("8", "*", 8.00, 1.25, 1.00, 65),
    key_sub("9", "(", 9.00, 1.25, 1.00, 73),
    key_sub("0", ")", 10.00, 1.25, 1.00, 81),
    key_sub("-", "_", 11.00, 1.25, 1.00, 89),
    key_sub("=", "+", 12.00, 1.25, 1.00, 97),
    key("Backspace", 13.00, 1.25, 2.00, 105),
    // Row 2: Top alpha row (14 keys)
    key("Tab", 0.00, 2.25, 1.50, 2),
    key("Q", 1.50, 2.25, 1.00, 10),
    key("W", 2.50, 2.25, 1.00, 18),
    key("E", 3.50, 2.25, 1.00, 26),
    key("R", 4.50, 2.25, 1.00, 34),
    key("T", 5.50, 2.25, 1.00, 42),
    key("Y", 6.50, 2.25, 1.00, 50),
    key("U", 7.50, 2.25, 1.00, 58),
    key("I", 8.50, 2.25, 1.00, 66),
    key("O", 9.50, 2.25, 1.00, 74),
    key("P", 10.50, 2.25, 1.00, 82),
    key_sub("[", "{", 11.50, 2.25, 1.00, 90),
    key_sub("]", "}", 12.50, 2.25, 1.00, 98),
    key_sub("\\", "|", 13.50, 2.25, 1.50, 106),
    // Row 3: Home row (14 keys)
    key("Caps", 0.00, 3.25, 1.75, 3),
    key("A", 1.75, 3.25, 1.00, 11),
    key("S", 2.75, 3.25, 1.00, 19),
    key("D", 3.75, 3.25, 1.00, 27),
    key("F", 4.75, 3.25, 1.00, 35),
    key("G", 5.75, 3.25, 1.00, 43),
    key("H", 6.75, 3.25, 1.00, 51),
    key("J", 7.75, 3.25, 1.00, 59),
    key("K", 8.75, 3.25, 1.00, 67),
    key("L", 9.75, 3.25, 1.00, 75),
    key_sub(";", ":", 10.75, 3.25, 1.00, 83),
    key_sub("'", "\"", 11.75, 3.25, 1.00, 91),
    key("Enter", 12.75, 3.25, 2.25, 107),
    key_sub("PgUp", "Home", 15.20, 3.25, 1.00, 114),
    // Row 4: Bottom alpha row (14 keys)
    key("Shift", 0.00, 4.25, 2.25, 4),
    key("Z", 2.25, 4.25, 1.00, 20),
    key("X", 3.25, 4.25, 1.00, 28),
    key("C", 4.25, 4.25, 1.00, 36),
    key("V", 5.25, 4.25, 1.00, 44),
    key("B", 6.25, 4.25, 1.00, 52),
    key("N", 7.25, 4.25, 1.00, 60),
    key("M", 8.25, 4.25, 1.00, 68),
    key_sub(",", "<", 9.25, 4.25, 1.00, 76),
    key_sub(".", ">", 10.25, 4.25, 1.00, 84),
    key_sub("/", "?", 11.25, 4.25, 1.00, 92),
    key("Shift", 12.25, 4.25, 1.75, 108),
    key("▲", 14.20, 4.25, 1.00, 116),
    key_sub("PgDn", "End", 15.20, 4.25, 1.00, 115),
    // Row 5: Bottom modifier & arrow row (9 keys)
    key("Ctrl", 0.00, 5.25, 1.25, 5),
    key("Win", 1.25, 5.25, 1.25, 13),
    key("Alt", 2.50, 5.25, 1.25, 21),
    key("Space", 3.75, 5.25, 6.25, 45),
    key("Alt", 10.00, 5.25, 1.25, 77),
    key("Fn", 11.25, 5.25, 1.25, 101),
    key("◀", 13.20, 5.25, 1.00, 109),
    key("▼", 14.20, 5.25, 1.00, 117),
    key("▶", 15.20, 5.25, 1.00, 125),
];
