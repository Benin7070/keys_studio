use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::device::capabilities::LightingBackendKind;
use crate::device::layout::KeyboardLayout;

const SYSFS_LED_INTERVAL: Duration = Duration::from_millis(66); // ~15 Hz upstream LED sysfs
const BINARY_SWITCH_INTERVAL: Duration = Duration::from_millis(85); // avoid rapid EC WMI toggling

/// Non-HID sysfs/platform backlight controller supporting standard upstream Linux
/// `/sys/class/leds/*kbd_backlight*` nodes and verified binary EC On/Off `brightness` switches.
/// Saves initial hardware values before overriding and restores them when turned OFF.
pub struct PlatformBacklightController {
    active_target: Option<ActiveTarget>,
    last_flush: Instant,
    last_payload: Option<String>,
}

enum ActiveTarget {
    HpOmenBinarySwitch {
        brightness_path: PathBuf,
        saved_brightness: Option<String>,
    },
    SysfsLed {
        led_path: PathBuf,
        max_brightness: u32,
        multicolor_rgb: bool,
        saved_brightness: Option<String>,
        saved_multi: Option<String>,
    },
}

impl PlatformBacklightController {
    pub fn new() -> Self {
        Self {
            active_target: None,
            last_flush: Instant::now() - BINARY_SWITCH_INTERVAL,
            last_payload: None,
        }
    }

    pub fn deactivate_and_restore(&mut self) {
        if let Some(target) = self.active_target.take() {
            restore_target(&target);
            self.last_payload = None;
        }
    }

    pub fn submit_frame(
        &mut self,
        backend: &LightingBackendKind,
        layout: &KeyboardLayout,
        key_colors: &[[u8; 3]],
        enabled: bool,
        can_drive_hardware: bool,
    ) {
        if !enabled || !can_drive_hardware || !is_platform_backend(backend) {
            self.deactivate_and_restore();
            return;
        }

        if !self.matches_backend(backend) {
            self.deactivate_and_restore();
            self.active_target = capture_initial_target(backend);
        }

        let interval = match self.active_target.as_ref() {
            Some(ActiveTarget::HpOmenBinarySwitch { .. }) => BINARY_SWITCH_INTERVAL,
            _ => SYSFS_LED_INTERVAL,
        };
        if self.last_flush.elapsed() < interval {
            return;
        }

        let Some(target) = self.active_target.as_ref() else {
            return;
        };

        match target {
            ActiveTarget::HpOmenBinarySwitch { brightness_path, .. } => {
                let any_on = has_lit_keys(key_colors);
                let payload = if any_on { "1" } else { "0" };
                if self.last_payload.as_deref() == Some(payload) {
                    return;
                }
                let _ = fs::write(brightness_path, payload);
                self.last_payload = Some(payload.to_string());
                self.last_flush = Instant::now();
            }
            ActiveTarget::SysfsLed {
                led_path,
                max_brightness,
                multicolor_rgb,
                ..
            } => {
                let zones = downsample_keys_to_zones(layout, key_colors, 1);
                let avg_rgb = zones.first().copied().unwrap_or([0, 0, 0]);
                let lum = average_deck_luminance(key_colors);
                let val = if *max_brightness == 1 {
                    u32::from(has_lit_keys(key_colors))
                } else {
                    (lum * (*max_brightness as f32))
                        .round()
                        .clamp(0.0, *max_brightness as f32) as u32
                };
                let payload = if *multicolor_rgb {
                    format!("{val}:{} {} {}", avg_rgb[0], avg_rgb[1], avg_rgb[2])
                } else {
                    val.to_string()
                };
                if self.last_payload.as_deref() == Some(payload.as_str()) {
                    return;
                }
                if *multicolor_rgb {
                    let _ = fs::write(
                        led_path.join("multi_intensity"),
                        format!("{} {} {}", avg_rgb[0], avg_rgb[1], avg_rgb[2]),
                    );
                }
                let _ = fs::write(led_path.join("brightness"), val.to_string());
                self.last_payload = Some(payload);
                self.last_flush = Instant::now();
            }
        }
    }

    fn matches_backend(&self, backend: &LightingBackendKind) -> bool {
        matches!(
            (&self.active_target, backend),
            (
                Some(ActiveTarget::HpOmenBinarySwitch { brightness_path: a, .. }),
                LightingBackendKind::LinuxHpOmenBinarySwitch { brightness_path: b }
            ) if a == b
        ) || matches!(
            (&self.active_target, backend),
            (
                Some(ActiveTarget::SysfsLed { led_path: a, .. }),
                LightingBackendKind::LinuxSysfsLed { led_path: b, .. }
            ) if a == b
        )
    }
}

impl Default for PlatformBacklightController {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for PlatformBacklightController {
    fn drop(&mut self) {
        self.deactivate_and_restore();
    }
}

fn is_platform_backend(backend: &LightingBackendKind) -> bool {
    matches!(
        backend,
        LightingBackendKind::LinuxHpOmenBinarySwitch { .. }
            | LightingBackendKind::LinuxSysfsLed { .. }
    )
}

fn capture_initial_target(backend: &LightingBackendKind) -> Option<ActiveTarget> {
    match backend {
        LightingBackendKind::LinuxHpOmenBinarySwitch { brightness_path } => {
            let saved_brightness = fs::read_to_string(brightness_path).ok();
            Some(ActiveTarget::HpOmenBinarySwitch {
                brightness_path: brightness_path.clone(),
                saved_brightness,
            })
        }
        LightingBackendKind::LinuxSysfsLed {
            led_path,
            max_brightness,
            multicolor_rgb,
        } => Some(ActiveTarget::SysfsLed {
            led_path: led_path.clone(),
            max_brightness: *max_brightness,
            multicolor_rgb: *multicolor_rgb,
            saved_brightness: fs::read_to_string(led_path.join("brightness")).ok(),
            saved_multi: multicolor_rgb
                .then(|| fs::read_to_string(led_path.join("multi_intensity")).ok())
                .flatten(),
        }),
        _ => None,
    }
}

fn restore_target(target: &ActiveTarget) {
    match target {
        ActiveTarget::HpOmenBinarySwitch {
            brightness_path,
            saved_brightness,
        } => {
            if let Some(prev) = saved_brightness {
                let _ = write_trimmed(brightness_path, prev);
            }
        }
        ActiveTarget::SysfsLed {
            led_path,
            saved_brightness,
            saved_multi,
            ..
        } => {
            if let Some(prev_multi) = saved_multi {
                let _ = write_trimmed(&led_path.join("multi_intensity"), prev_multi);
            }
            if let Some(prev_b) = saved_brightness {
                let _ = write_trimmed(&led_path.join("brightness"), prev_b);
            }
        }
    }
}

fn write_trimmed(path: &Path, val: &str) -> std::io::Result<()> {
    fs::write(path, val.trim())
}

/// Maps arbitrary per-key spatial RGB output onto `zone_count` horizontal spatial zones.
pub fn downsample_keys_to_zones(
    layout: &KeyboardLayout,
    key_colors: &[[u8; 3]],
    zone_count: usize,
) -> Vec<[u8; 3]> {
    let n = zone_count.max(1);
    let mut accum = vec![(0u32, 0u32, 0u32, 0u32); n];
    let w = layout.width_u.max(1.0);

    for (idx, key) in layout.keys.iter().enumerate() {
        let Some(&[r, g, b]) = key_colors.get(idx) else {
            continue;
        };
        let (cx, _) = key.center();
        let z = (((cx / w) * n as f32).floor() as usize).min(n - 1);
        accum[z].0 += u32::from(r);
        accum[z].1 += u32::from(g);
        accum[z].2 += u32::from(b);
        accum[z].3 += 1;
    }

    accum
        .into_iter()
        .map(|(r, g, b, count)| {
            [
                r.checked_div(count).unwrap_or(0) as u8,
                g.checked_div(count).unwrap_or(0) as u8,
                b.checked_div(count).unwrap_or(0) as u8,
            ]
        })
        .collect()
}

pub fn has_lit_keys(key_colors: &[[u8; 3]]) -> bool {
    key_colors
        .iter()
        .any(|&[r, g, b]| r >= 12 || g >= 12 || b >= 12)
}

pub fn average_deck_luminance(key_colors: &[[u8; 3]]) -> f32 {
    if key_colors.is_empty() {
        return 0.0;
    }
    let sum: f32 = key_colors
        .iter()
        .map(|&[r, g, b]| {
            (0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b)) / 255.0
        })
        .sum();
    (sum / key_colors.len() as f32).clamp(0.0, 1.0)
}
