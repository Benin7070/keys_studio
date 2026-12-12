use std::path::PathBuf;

use crate::device::hid_desc::HardwareLayoutProbe;
use crate::device::keyboard_id::KeyboardIdentity;

/// Bitflag capability tags describing a keyboard's verified backlight & RGB control features.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CapabilityTags(pub u32);

impl CapabilityTags {
    pub const NONE: Self = Self(0);
    pub const BACKLIGHT_PRESENT: Self = Self(1 << 0);
    pub const MODIFIABLE: Self = Self(1 << 1);
    pub const BINARY_SWITCH: Self = Self(1 << 2);
    pub const BRIGHTNESS_CONTROL: Self = Self(1 << 3);
    pub const COLOR_CUSTOMIZABLE: Self = Self(1 << 4);
    pub const MULTI_ZONE_RGB: Self = Self(1 << 5);
    pub const PER_KEY_RGB: Self = Self(1 << 6);
    pub const HIGH_RATE_STREAM: Self = Self(1 << 7);

    pub const fn contains(self, required: Self) -> bool {
        (self.0 & required.0) == required.0
    }

    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub const fn missing(self, required: Self) -> Self {
        Self(required.0 & !self.0)
    }

    pub fn tag_names(self) -> Vec<&'static str> {
        const TABLE: [(CapabilityTags, &str); 8] = [
            (CapabilityTags::BACKLIGHT_PRESENT, "BACKLIGHT"),
            (CapabilityTags::MODIFIABLE, "MODIFIABLE"),
            (CapabilityTags::BINARY_SWITCH, "ON_OFF_SWITCH"),
            (CapabilityTags::BRIGHTNESS_CONTROL, "DIMMING"),
            (CapabilityTags::COLOR_CUSTOMIZABLE, "RGB_COLOR"),
            (CapabilityTags::MULTI_ZONE_RGB, "MULTI_ZONE"),
            (CapabilityTags::PER_KEY_RGB, "PER_KEY"),
            (CapabilityTags::HIGH_RATE_STREAM, "60HZ_STREAM"),
        ];
        TABLE
            .iter()
            .filter_map(|&(flag, name)| self.contains(flag).then_some(name))
            .collect()
    }

    /// Formats a clear human-readable explanation of why required tags are not met on this keyboard.
    pub fn describe_missing(self, missing: Self, granularity: ColorCapability) -> String {
        if missing.0 == 0 {
            return String::new();
        }
        if !self.contains(CapabilityTags::BACKLIGHT_PRESENT) {
            return "No hardware backlight detected on this keyboard".to_string();
        }
        if !self.contains(CapabilityTags::MODIFIABLE)
            && missing.contains(CapabilityTags::MODIFIABLE)
        {
            return "Hardware backlight is not software-modifiable (firmware/Fn hotkey only or read-only)".to_string();
        }

        let mut parts: Vec<&'static str> = Vec::new();
        if missing.contains(CapabilityTags::PER_KEY_RGB) {
            parts.push("Per-Key RGB LEDs");
        } else if missing.contains(CapabilityTags::MULTI_ZONE_RGB) {
            parts.push("Multi-Zone RGB");
        }
        if missing.contains(CapabilityTags::COLOR_CUSTOMIZABLE) {
            parts.push("RGB Color Control");
        }
        if missing.contains(CapabilityTags::BRIGHTNESS_CONTROL) {
            parts.push("Multi-Level Brightness Dimming");
        }
        if missing.contains(CapabilityTags::HIGH_RATE_STREAM) {
            parts.push("High-Rate 60Hz Streaming");
        }
        if missing.contains(CapabilityTags::BINARY_SWITCH) && parts.is_empty() {
            parts.push("Backlight Switch Control");
        }

        let hw_note = match granularity {
            ColorCapability::BinaryOnOff => " (this keyboard only supports binary On/Off)",
            ColorCapability::Monochrome => " (this keyboard is single-color only)",
            _ => "",
        };

        if parts.is_empty() {
            format!("Hardware lacks required capabilities{hw_note}")
        } else {
            format!("Requires {}{hw_note}", parts.join(", "))
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorCapability {
    None,
    BinaryOnOff,
    Monochrome,
    MultiZoneRgb(usize),
    PerKeyRgb(usize),
}

impl ColorCapability {
    pub fn label(self) -> String {
        match self {
            Self::None => "No Backlight".to_string(),
            Self::BinaryOnOff => "Binary On/Off Switch".to_string(),
            Self::Monochrome => "Dimmable Single-Color".to_string(),
            Self::MultiZoneRgb(n) => format!("{n}-Zone RGB"),
            Self::PerKeyRgb(n) => format!("Per-Key RGB ({n} slots)"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LightingBackendKind {
    None,
    EvisionHid {
        usage_page: u16,
        map_size: usize,
    },
    LinuxHpOmenBinarySwitch {
        brightness_path: PathBuf,
    },
    LinuxSysfsLed {
        led_path: PathBuf,
        max_brightness: u32,
        multicolor_rgb: bool,
    },
    VendorHidGeneric {
        usage_page: u16,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapabilityCheckRow {
    pub label: &'static str,
    pub present: bool,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyboardCapabilities {
    pub tags: CapabilityTags,
    pub has_backlight: bool,
    pub is_modifiable: bool,
    pub has_brightness_control: bool,
    pub has_color_control: bool,
    pub granularity: ColorCapability,
    pub backend: LightingBackendKind,
    pub summary: String,
    pub checks: Vec<CapabilityCheckRow>,
}

impl Default for KeyboardCapabilities {
    fn default() -> Self {
        Self::from_parts(
            CapabilityTags::NONE,
            ColorCapability::None,
            LightingBackendKind::None,
            "No verified hardware backlight detected",
            "Unavailable",
            "None",
        )
    }
}

impl KeyboardCapabilities {
    fn from_parts(
        tags: CapabilityTags,
        granularity: ColorCapability,
        backend: LightingBackendKind,
        summary: impl Into<String>,
        modify_detail: impl Into<String>,
        brightness_detail: impl Into<String>,
    ) -> Self {
        let has_backlight = tags.contains(CapabilityTags::BACKLIGHT_PRESENT);
        let is_modifiable = tags.contains(CapabilityTags::MODIFIABLE);
        let has_brightness_control = tags.contains(CapabilityTags::BRIGHTNESS_CONTROL);
        let has_binary = tags.contains(CapabilityTags::BINARY_SWITCH);
        let has_color_control = tags.contains(CapabilityTags::COLOR_CUSTOMIZABLE);

        let checks = vec![
            CapabilityCheckRow {
                label: "Backlight",
                present: has_backlight,
                detail: if has_backlight {
                    "Present".to_string()
                } else {
                    "Not detected".to_string()
                },
            },
            CapabilityCheckRow {
                label: "Modifiable",
                present: is_modifiable,
                detail: modify_detail.into(),
            },
            CapabilityCheckRow {
                label: "Brightness",
                present: has_brightness_control || has_binary,
                detail: brightness_detail.into(),
            },
            CapabilityCheckRow {
                label: "Color Mode",
                present: has_color_control,
                detail: if has_color_control {
                    "RGB Adjustable".to_string()
                } else if has_backlight {
                    "Fixed Single Color".to_string()
                } else {
                    "None".to_string()
                },
            },
            CapabilityCheckRow {
                label: "LED Control",
                present: !matches!(granularity, ColorCapability::None),
                detail: granularity.label(),
            },
        ];

        Self {
            tags,
            has_backlight,
            is_modifiable,
            has_brightness_control,
            has_color_control,
            granularity,
            backend,
            summary: summary.into(),
            checks,
        }
    }

    pub fn binary_switch_profile() -> Self {
        Self::from_parts(
            CapabilityTags::BACKLIGHT_PRESENT
                .union(CapabilityTags::MODIFIABLE)
                .union(CapabilityTags::BINARY_SWITCH),
            ColorCapability::BinaryOnOff,
            LightingBackendKind::LinuxHpOmenBinarySwitch {
                brightness_path: PathBuf::from("/sys/devices/platform/hp-omen-extra/brightness"),
            },
            "Binary On/Off Switch (test)",
            "EC On/Off writable",
            "Binary On/Off only (0/1)",
        )
    }
}

/// Deep capability check across verified HID firmware handshakes, upstream OS LED interfaces,
/// and strict EC/WMI validation (never trusting unverified multi-zone sysfs files).
pub fn probe_keyboard_capabilities(
    identity: &KeyboardIdentity,
    hid_probe: &HardwareLayoutProbe,
    is_supported_rgb_hid: bool,
    hid_open_ok: bool,
    hid_error: Option<&str>,
    map_size: Option<usize>,
) -> KeyboardCapabilities {
    // 1) EVision V2 / Verified Per-Key RGB HID keyboard
    if is_supported_rgb_hid {
        let usage_page = hid_probe.vendor_rgb_usage_page.unwrap_or(0xFF1C);
        let slots = map_size.unwrap_or(128);
        let mut tags = CapabilityTags::BACKLIGHT_PRESENT
            .union(CapabilityTags::BINARY_SWITCH)
            .union(CapabilityTags::BRIGHTNESS_CONTROL)
            .union(CapabilityTags::COLOR_CUSTOMIZABLE)
            .union(CapabilityTags::MULTI_ZONE_RGB)
            .union(CapabilityTags::PER_KEY_RGB);

        let modify_detail = if hid_open_ok {
            tags = tags
                .union(CapabilityTags::MODIFIABLE)
                .union(CapabilityTags::HIGH_RATE_STREAM);
            "HID Read/Write OK (60Hz EVision V2)".to_string()
        } else {
            hid_error
                .unwrap_or("HID permission denied / device busy")
                .to_string()
        };

        return KeyboardCapabilities::from_parts(
            tags,
            ColorCapability::PerKeyRgb(slots),
            LightingBackendKind::EvisionHid {
                usage_page,
                map_size: slots,
            },
            format!(
                "{} · Per-Key RGB ({slots} slots) · {}",
                identity.display_name(),
                if hid_open_ok { "Writable" } else { "Locked" }
            ),
            modify_detail,
            "Smooth 0-100% + Per-Key RGB",
        );
    }

    // 2) Internal laptop/platform keyboard checks: prefer upstream `/sys/class/leds/*kbd_backlight*`,
    //    and strictly verify EC binary On/Off if third-party `hp-omen-extra` is installed.
    if identity.is_internal {
        #[cfg(target_os = "linux")]
        if let Some(platform_caps) = linux_probe::probe_internal_backlight(identity) {
            return platform_caps;
        }
    }

    // 3) External HID keyboard exposing USB-IF LampArray (0x59) or unknown vendor page (>= 0xFF00)
    if hid_probe.has_hid_lamp_array || hid_probe.vendor_rgb_usage_page.is_some() {
        let page = if hid_probe.has_hid_lamp_array {
            0x0059
        } else {
            hid_probe.vendor_rgb_usage_page.unwrap_or(0xFF00)
        };
        let tags = CapabilityTags::BACKLIGHT_PRESENT;
        return KeyboardCapabilities::from_parts(
            tags,
            ColorCapability::Monochrome,
            LightingBackendKind::VendorHidGeneric { usage_page: page },
            format!("Detected HID Lighting Page 0x{page:04X} (Driver Not Implemented)"),
            "Protocol driver not implemented for this VID:PID",
            "Unknown (unimplemented HID page)",
        );
    }

    KeyboardCapabilities::default()
}

#[cfg(target_os = "linux")]
pub mod linux_probe {
    use std::collections::HashMap;
    use std::fs;
    use std::os::unix::fs::MetadataExt;
    use std::path::{Path, PathBuf};
    use std::sync::{Mutex, OnceLock};

    use super::{
        CapabilityTags, ColorCapability, KeyboardCapabilities, LightingBackendKind,
    };
    use crate::device::keyboard_id::KeyboardIdentity;

    pub fn probe_internal_backlight(_identity: &KeyboardIdentity) -> Option<KeyboardCapabilities> {
        // Prefer standard upstream Linux LED subsystem (`/sys/class/leds/*kbd_backlight*`).
        if let Some(caps) = probe_sysfs_kbd_leds(Path::new("/sys/class/leds")) {
            return Some(caps);
        }

        // Conservative check for HP companion driver: ignore unverified `zone0..7` files
        // and only expose verified readable/writable binary EC On/Off `brightness` (`0`/`1`).
        let omen_dir = Path::new("/sys/devices/platform/hp-omen-extra");
        if omen_dir.exists()
            && let Some(caps) = probe_hp_omen_binary_only(omen_dir)
        {
            return Some(caps);
        }

        None
    }

    fn probe_hp_omen_binary_only(base_path: &Path) -> Option<KeyboardCapabilities> {
        let brightness_path = base_path.join("brightness");
        if !brightness_path.exists() {
            return None;
        }

        // Verify the BIOS WMI query actually responds with a valid binary value (`0` or `1`)
        // instead of blindly trusting sysfs filenames.
        let raw = fs::read_to_string(&brightness_path).ok()?;
        let val = raw.trim();
        if !matches!(val, "0" | "1") {
            return None;
        }

        let posix_writable = is_path_writable(&brightness_path);
        let hw_persists = if posix_writable {
            verify_binary_switch_roundtrip(&brightness_path, val)
        } else {
            false
        };

        let mut tags = CapabilityTags::BACKLIGHT_PRESENT.union(CapabilityTags::BINARY_SWITCH);
        if hw_persists {
            tags = tags.union(CapabilityTags::MODIFIABLE);
        }

        let (summary, modify_detail) = if !posix_writable {
            (
                "HP EC Backlight (Read-Only · Not in omen-hw group)",
                "Permission denied (not in omen-hw group)",
            )
        } else if hw_persists {
            (
                "HP EC Backlight (Binary On/Off Verified · Unverified RGB ignored) · Writable",
                "EC On/Off writable & verified (hp-omen-extra)",
            )
        } else {
            (
                "HP EC Backlight (WMI writes ignored by BIOS · Fn hotkey only)",
                "BIOS WMI query ignores 0/1 writes (use Fn hotkey)",
            )
        };

        Some(KeyboardCapabilities::from_parts(
            tags,
            ColorCapability::BinaryOnOff,
            LightingBackendKind::LinuxHpOmenBinarySwitch { brightness_path },
            summary,
            modify_detail,
            "Binary On/Off only (0/1, no dimming)",
        ))
    }

    /// Verifies once per path per session whether writing a toggled `"0"`/`"1"` value
    /// to `brightness_path` actually persists on readback, restoring the original value.
    fn verify_binary_switch_roundtrip(brightness_path: &Path, initial_val: &str) -> bool {
        static CACHE: OnceLock<Mutex<HashMap<PathBuf, bool>>> = OnceLock::new();
        let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        let key = fs::canonicalize(brightness_path).unwrap_or_else(|_| brightness_path.to_path_buf());
        if let Some(&cached) = cache.lock().unwrap().get(&key) {
            return cached;
        }

        let target = if initial_val == "1" { "0" } else { "1" };
        let persisted = fs::write(brightness_path, target).is_ok()
            && fs::read_to_string(brightness_path)
                .ok()
                .is_some_and(|s| s.trim() == target);
        let _ = fs::write(brightness_path, initial_val);

        cache.lock().unwrap().insert(key, persisted);
        persisted
    }

    pub fn probe_sysfs_kbd_leds(leds_dir: &Path) -> Option<KeyboardCapabilities> {
        let entries = fs::read_dir(leds_dir).ok()?;
        let mut best: Option<KeyboardCapabilities> = None;

        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if !name.contains("kbd_backlight") {
                continue;
            }
            let led_path = entry.path();
            let brightness_path = led_path.join("brightness");
            if !brightness_path.exists() {
                continue;
            }

            let max_brightness = fs::read_to_string(led_path.join("max_brightness"))
                .ok()
                .and_then(|s| s.trim().parse::<u32>().ok())
                .unwrap_or(1)
                .max(1);

            let multi_intensity = led_path.join("multi_intensity");
            let multicolor_rgb = multi_intensity.exists();
            let writable = is_path_writable(&brightness_path)
                || (multicolor_rgb && is_path_writable(&multi_intensity));

            let mut tags = CapabilityTags::BACKLIGHT_PRESENT.union(CapabilityTags::BINARY_SWITCH);
            if max_brightness > 1 || multicolor_rgb {
                tags = tags.union(CapabilityTags::BRIGHTNESS_CONTROL);
            }
            if writable {
                tags = tags.union(CapabilityTags::MODIFIABLE);
            }
            if multicolor_rgb {
                tags = tags.union(CapabilityTags::COLOR_CUSTOMIZABLE);
            }

            let (granularity, bright_detail) = if multicolor_rgb {
                (
                    ColorCapability::MultiZoneRgb(1),
                    format!("0..{max_brightness} + RGB intensity"),
                )
            } else if max_brightness > 1 {
                (ColorCapability::Monochrome, format!("0..{max_brightness} steps"))
            } else {
                (ColorCapability::BinaryOnOff, "Binary On/Off (max=1)".to_string())
            };

            let caps = KeyboardCapabilities::from_parts(
                tags,
                granularity,
                LightingBackendKind::LinuxSysfsLed {
                    led_path,
                    max_brightness,
                    multicolor_rgb,
                },
                format!(
                    "Sysfs kbd_backlight ({}, max={max_brightness}) · {}",
                    if multicolor_rgb {
                        "RGB"
                    } else if max_brightness > 1 {
                        "Dimmable Single-Color"
                    } else {
                        "Binary On/Off"
                    },
                    if writable { "Writable" } else { "Read-Only" }
                ),
                if writable {
                    "Sysfs LED writable"
                } else {
                    "Sysfs LED read-only (needs udev/logind permission)"
                },
                bright_detail,
            );

            if caps.has_color_control || best.is_none() {
                best = Some(caps);
            }
        }
        best
    }

    /// Checks whether current process UID/GIDs have POSIX write access on `path`
    /// without opening the sysfs node in write mode.
    fn is_path_writable(path: &Path) -> bool {
        let Ok(meta) = fs::metadata(path) else {
            return false;
        };
        let mode = meta.mode();
        let (euid, egid, groups) = current_process_ids();
        if euid == 0 {
            return true;
        }
        if meta.uid() == euid {
            return (mode & 0o200) != 0;
        }
        if meta.gid() == egid || groups.contains(&meta.gid()) {
            return (mode & 0o020) != 0;
        }
        (mode & 0o002) != 0
    }

    fn current_process_ids() -> (u32, u32, Vec<u32>) {
        let mut euid = u32::MAX;
        let mut egid = u32::MAX;
        let mut groups = Vec::new();
        if let Ok(status) = fs::read_to_string("/proc/self/status") {
            for line in status.lines() {
                if let Some(rest) = line.strip_prefix("Uid:") {
                    euid = rest
                        .split_whitespace()
                        .nth(1)
                        .and_then(|s| s.parse::<u32>().ok())
                        .unwrap_or(u32::MAX);
                } else if let Some(rest) = line.strip_prefix("Gid:") {
                    egid = rest
                        .split_whitespace()
                        .nth(1)
                        .and_then(|s| s.parse::<u32>().ok())
                        .unwrap_or(u32::MAX);
                } else if let Some(rest) = line.strip_prefix("Groups:") {
                    groups.extend(
                        rest.split_whitespace()
                            .filter_map(|s| s.parse::<u32>().ok()),
                    );
                }
            }
        }
        (euid, egid, groups)
    }

    pub fn probe_hp_omen_path(path: &Path) -> Option<KeyboardCapabilities> {
        probe_hp_omen_binary_only(path)
    }

    pub fn probe_sysfs_leds_dir(path: &Path) -> Option<KeyboardCapabilities> {
        probe_sysfs_kbd_leds(path)
    }
}
