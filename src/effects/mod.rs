pub mod ambient;
pub mod binary_switch;
pub mod butterfly;
pub mod drag_hover;
pub mod voice_orb;

use std::time::Instant;

use crate::audio::{AudioSnapshot, AudioSourceMode, VoiceModelKind};
use crate::device::capabilities::{CapabilityTags, KeyboardCapabilities};
use crate::device::layout::{EVISION_75_KEYS, KeyboardLayout};
use crate::effects::ambient::AmbientBacklightState;
use crate::effects::binary_switch::BinarySwitchEffectsState;
use crate::effects::butterfly::ButterflyState;
use crate::effects::drag_hover::DragHoverState;
use crate::effects::voice_orb::VoiceOrbState;

pub use crate::effects::butterfly::{Particle, ParticleKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectMatchTier {
    NativeHardware,
    ZoneAdapted,
    BrightnessAdapted,
    PreviewOnly { missing: CapabilityTags },
}

impl EffectMatchTier {
    pub fn is_hardware_compatible(self) -> bool {
        !matches!(self, Self::PreviewOnly { .. })
    }

    pub fn badge(self) -> &'static str {
        match self {
            Self::NativeHardware => "Supported",
            Self::ZoneAdapted => "Zone-Adapted",
            Self::BrightnessAdapted => "Brightness-Adapted",
            Self::PreviewOnly { .. } => "Not Supported",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveEffect {
    DragHover,
    ButterflyEqualizer,
    VoiceOrbBassOuter,
    AmbientBacklight,
    BeatStrobe,
    TempoFlash,
}

impl ActiveEffect {
    pub const ALL: [Self; 6] = [
        Self::DragHover,
        Self::ButterflyEqualizer,
        Self::VoiceOrbBassOuter,
        Self::AmbientBacklight,
        Self::BeatStrobe,
        Self::TempoFlash,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ActiveEffect::DragHover => "Drag-Hover Glow",
            ActiveEffect::ButterflyEqualizer => "Butterfly Equalizer",
            ActiveEffect::VoiceOrbBassOuter => "Voice Orb + Bass",
            ActiveEffect::AmbientBacklight => "Audio Dimming Wave",
            ActiveEffect::BeatStrobe => "Audio Beat Flash (On/Off)",
            ActiveEffect::TempoFlash => "Steady / Tempo Blink (On/Off)",
        }
    }

    pub fn needs_audio(self) -> bool {
        matches!(
            self,
            Self::ButterflyEqualizer
                | Self::VoiceOrbBassOuter
                | Self::AmbientBacklight
                | Self::BeatStrobe
        )
    }

    pub const fn native_required_tags(self) -> CapabilityTags {
        let rw = CapabilityTags::BACKLIGHT_PRESENT.union(CapabilityTags::MODIFIABLE);
        match self {
            Self::DragHover | Self::ButterflyEqualizer | Self::VoiceOrbBassOuter => rw
                .union(CapabilityTags::BRIGHTNESS_CONTROL)
                .union(CapabilityTags::PER_KEY_RGB)
                .union(CapabilityTags::COLOR_CUSTOMIZABLE)
                .union(CapabilityTags::HIGH_RATE_STREAM),
            Self::AmbientBacklight => rw.union(CapabilityTags::BRIGHTNESS_CONTROL),
            Self::BeatStrobe | Self::TempoFlash => rw.union(CapabilityTags::BINARY_SWITCH),
        }
    }

    pub fn evaluate_compatibility(self, caps: &KeyboardCapabilities) -> EffectMatchTier {
        let native_req = self.native_required_tags();
        if caps.tags.contains(native_req) {
            return EffectMatchTier::NativeHardware;
        }

        let zone_req = CapabilityTags::BACKLIGHT_PRESENT
            .union(CapabilityTags::MODIFIABLE)
            .union(CapabilityTags::MULTI_ZONE_RGB)
            .union(CapabilityTags::COLOR_CUSTOMIZABLE);
        let bright_req = CapabilityTags::BACKLIGHT_PRESENT
            .union(CapabilityTags::MODIFIABLE)
            .union(CapabilityTags::BRIGHTNESS_CONTROL);

        match self {
            Self::DragHover => EffectMatchTier::PreviewOnly {
                missing: caps.tags.missing(native_req),
            },
            Self::ButterflyEqualizer | Self::VoiceOrbBassOuter => {
                if caps.tags.contains(zone_req) {
                    EffectMatchTier::ZoneAdapted
                } else if self == Self::ButterflyEqualizer && caps.tags.contains(bright_req) {
                    EffectMatchTier::BrightnessAdapted
                } else {
                    EffectMatchTier::PreviewOnly {
                        missing: caps.tags.missing(native_req),
                    }
                }
            }
            Self::AmbientBacklight => {
                if caps.tags.contains(zone_req) {
                    EffectMatchTier::ZoneAdapted
                } else {
                    EffectMatchTier::PreviewOnly {
                        missing: caps.tags.missing(native_req),
                    }
                }
            }
            Self::BeatStrobe | Self::TempoFlash => EffectMatchTier::PreviewOnly {
                missing: caps.tags.missing(native_req),
            },
        }
    }

    pub fn unsupported_reason(self, caps: &KeyboardCapabilities) -> Option<String> {
        match self.evaluate_compatibility(caps) {
            EffectMatchTier::PreviewOnly { missing } => {
                Some(caps.tags.describe_missing(missing, caps.granularity))
            }
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorMode {
    Static,
    MultiColor,
    Magic,
}

impl ColorMode {
    pub fn label(self) -> &'static str {
        match self {
            ColorMode::Static => "Static Color",
            ColorMode::MultiColor => "Multi-Color",
            ColorMode::Magic => "Magic Mode",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BandReactorConfig {
    /// Minimum level (`0.0..=48.0`) before reaction starts; levels at or below `cutoff` are avoided.
    pub cutoff: f32,
    /// Threshold (`cutoff + 1.0..=50.0`) separating gentle (`cutoff..high`) from high-impact (`high..50`) reaction.
    pub high: f32,
}

impl BandReactorConfig {
    pub const fn new(cutoff: f32, high: f32) -> Self {
        Self { cutoff, high }
    }

    /// Maps a `0.0..=50.0` band level into `[0.0, 1.0]` with cutoff avoidance and two-stage scaling.
    pub fn evaluate(self, level_0_to_50: f32) -> f32 {
        let cutoff = self.cutoff.clamp(0.0, 48.0);
        let high = self.high.clamp(cutoff + 1.0, 50.0);
        let lvl = level_0_to_50.clamp(0.0, 50.0);

        if lvl <= cutoff {
            0.0
        } else if lvl <= high {
            let t = (lvl - cutoff) / (high - cutoff);
            t * 0.45
        } else {
            let denom = (50.0 - high).max(1.0);
            let t = ((lvl - high) / denom).clamp(0.0, 1.0);
            0.45 + t.powf(0.85) * 0.55
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BandReactors {
    pub bass: BandReactorConfig,
    pub mid: BandReactorConfig,
    pub high: BandReactorConfig,
}

impl Default for BandReactors {
    fn default() -> Self {
        Self {
            bass: BandReactorConfig::new(30.0, 40.0),
            mid: BandReactorConfig::new(24.0, 38.0),
            high: BandReactorConfig::new(22.0, 36.0),
        }
    }
}

#[derive(Debug, Clone)]
pub struct EffectConfig {
    pub enabled: bool,
    pub active_effect: ActiveEffect,
    pub color_mode: ColorMode,
    pub static_color: [u8; 3],
    pub multi_colors: Vec<[u8; 3]>,
    pub brightness: f32,
    // Drag-Hover options
    pub glow_radius_u: f32,
    pub neighbor_dim: f32,
    pub hold_fade_secs: f32,
    pub magic_reactivity: f32,
    // Butterfly & Voice Orb audio options
    pub audio_source: AudioSourceMode,
    pub voice_model: VoiceModelKind,
    pub auto_gain: bool,
    pub audio_sensitivity: f32,
    pub flap_speed: f32,
    pub particle_spread: f32,
    pub outer_disturbance: f32,
    pub stereo_wings: bool,
    pub orb_base_radius_u: f32,
    pub orb_voice_scale: f32,
    pub strobe_hold_secs: f32,
    pub blink_rate_hz: f32,
    pub blink_duty: f32,
    pub reactors: BandReactors,
}

impl Default for EffectConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            active_effect: ActiveEffect::DragHover,
            color_mode: ColorMode::Static,
            static_color: [0, 212, 255],
            multi_colors: vec![[255, 175, 40], [0, 212, 255], [255, 50, 175]],
            brightness: 1.0,
            glow_radius_u: 2.2,
            neighbor_dim: 0.42,
            hold_fade_secs: 0.22,
            magic_reactivity: 1.0,
            audio_source: AudioSourceMode::SystemLoopback,
            voice_model: VoiceModelKind::Hybrid,
            auto_gain: false,
            audio_sensitivity: 1.0,
            flap_speed: 1.0,
            particle_spread: 1.0,
            outer_disturbance: 1.0,
            stereo_wings: true,
            orb_base_radius_u: 1.15,
            orb_voice_scale: 1.1,
            strobe_hold_secs: 0.14,
            blink_rate_hz: 1.2,
            blink_duty: 0.50,
            reactors: BandReactors::default(),
        }
    }
}

pub(crate) struct MagicState {
    pub current_hue: f32,
    pub target_hue: f32,
    pub current_sat: f32,
    pub target_sat: f32,
    pub hue_spread: f32,
    pub next_random_dist: f32,
    pub rng_state: u64,
    pub last_dir: (f32, f32),
}

impl MagicState {
    pub fn new(seed: u64) -> Self {
        Self {
            current_hue: 195.0,
            target_hue: 220.0,
            current_sat: 0.92,
            target_sat: 0.95,
            hue_spread: 38.0,
            next_random_dist: 0.6,
            rng_state: seed.max(0x9E37_79B9_7F4A_7C15),
            last_dir: (1.0, 0.0),
        }
    }

    pub fn next_f32(&mut self) -> f32 {
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng_state = x;
        ((x >> 40) as f32) / ((1u32 << 24) as f32)
    }

    pub fn on_motion(&mut self, dx: f32, dy: f32, dist_u: f32, dt: f32, reactivity: f32) {
        let speed = dist_u / dt.max(0.001);
        let dir = if dist_u > 1e-4 {
            (dx / dist_u, dy / dist_u)
        } else {
            self.last_dir
        };

        let dot = dir.0 * self.last_dir.0 + dir.1 * self.last_dir.1;
        self.last_dir = dir;

        let speed_boost = (1.0 + speed * 0.08).min(2.6);
        self.target_hue = (self.target_hue + dist_u * 26.0 * reactivity * speed_boost) % 360.0;

        self.next_random_dist -= dist_u * reactivity;
        if self.next_random_dist <= 0.0 || dot < 0.25 {
            let jitter = (self.next_f32() - 0.3) * 115.0 * reactivity;
            self.target_hue = (self.target_hue + jitter).rem_euclid(360.0);
            self.target_sat = 0.78 + self.next_f32() * 0.22;
            self.hue_spread = 24.0 + self.next_f32() * 44.0;
            self.next_random_dist = 0.65 + self.next_f32() * 1.4;
        }
    }

    pub fn on_audio(&mut self, audio: &AudioSnapshot, dt: f32, reactivity: f32) {
        let drift = (0.5 + audio.overall * 2.5 + audio.high * 1.5) * 18.0 * dt * reactivity;
        self.target_hue = (self.target_hue + drift).rem_euclid(360.0);
        if audio.beat_pulse > 0.45 && self.next_f32() > 0.45 {
            let jump = (self.next_f32() - 0.2) * 85.0 * reactivity;
            self.target_hue = (self.target_hue + jump).rem_euclid(360.0);
            self.target_sat = 0.82 + self.next_f32() * 0.18;
        }
    }

    pub fn step_smooth(&mut self, dt: f32) {
        let blend = 1.0 - (-dt * 7.5).exp();
        let mut diff = self.target_hue - self.current_hue;
        if diff > 180.0 {
            diff -= 360.0;
        } else if diff < -180.0 {
            diff += 360.0;
        }
        self.current_hue = (self.current_hue + diff * blend).rem_euclid(360.0);
        self.current_sat += (self.target_sat - self.current_sat) * blend;
    }
}

pub struct EffectEngine {
    drag_hover: DragHoverState,
    butterfly: ButterflyState,
    voice_orb: VoiceOrbState,
    ambient: AmbientBacklightState,
    binary_switch: BinarySwitchEffectsState,
    magic: MagicState,
    pub particles: Vec<Particle>,
    /// Per-key output `[R, G, B]` matching `active_layout.keys` order.
    pub key_colors: Vec<[u8; 3]>,
    /// Firmware LED matrix output `[R, G, B]` indexed by `led_index` (`128` entries).
    pub hardware_leds: [[u8; 3]; 128],
}

impl EffectEngine {
    pub fn new() -> Self {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0xA5A5_5A5A_1234_5678);

        Self {
            drag_hover: DragHoverState::new(),
            butterfly: ButterflyState::new(),
            voice_orb: VoiceOrbState::new(),
            ambient: AmbientBacklightState::new(),
            binary_switch: BinarySwitchEffectsState::new(),
            magic: MagicState::new(seed),
            particles: Vec::with_capacity(butterfly::MAX_PARTICLES),
            key_colors: vec![[0, 0, 0]; EVISION_75_KEYS.len()],
            hardware_leds: [[0, 0, 0]; 128],
        }
    }

    pub fn motion_energy(&self) -> f32 {
        self.drag_hover.motion_energy
    }

    pub fn is_actively_moving(&self) -> bool {
        self.drag_hover.is_actively_moving
    }

    pub fn current_magic_preview_rgb(&self) -> [u8; 3] {
        hsv_to_rgb(self.magic.current_hue, self.magic.current_sat, 1.0)
    }

    pub fn magic_hue(&self) -> f32 {
        self.magic.current_hue
    }

    pub fn orb_visual(&self) -> (f32, f32, f32, f32) {
        (
            self.voice_orb.orb_x,
            self.voice_orb.orb_y,
            self.voice_orb.orb_radius,
            self.voice_orb.voice_drive,
        )
    }

    /// Advance the active lighting simulation by `dt_secs` on the given `layout`.
    pub fn step(
        &mut self,
        layout: &KeyboardLayout,
        cfg: &EffectConfig,
        cursor_u: Option<(f32, f32)>,
        audio: &AudioSnapshot,
        now: Instant,
        dt_secs: f32,
    ) {
        let dt = dt_secs.clamp(0.001, 0.1);
        if self.key_colors.len() != layout.keys.len() {
            self.key_colors.resize(layout.keys.len(), [0, 0, 0]);
        }

        if !cfg.enabled {
            self.drag_hover.reset(cursor_u);
            self.particles.clear();
            self.clear_outputs();
            return;
        }

        match cfg.active_effect {
            ActiveEffect::DragHover => {
                self.particles.clear();
                self.drag_hover.step(
                    layout,
                    cfg,
                    &mut self.magic,
                    cursor_u,
                    now,
                    dt,
                    &mut self.key_colors,
                    &mut self.hardware_leds,
                );
            }
            ActiveEffect::ButterflyEqualizer => {
                self.drag_hover.reset(cursor_u);
                self.butterfly.step(
                    layout,
                    cfg,
                    &mut self.magic,
                    audio,
                    dt,
                    &mut self.particles,
                    &mut self.key_colors,
                    &mut self.hardware_leds,
                );
            }
            ActiveEffect::VoiceOrbBassOuter => {
                self.drag_hover.reset(cursor_u);
                self.particles.clear();
                self.voice_orb.step(
                    layout,
                    cfg,
                    &mut self.magic,
                    audio,
                    dt,
                    &mut self.key_colors,
                    &mut self.hardware_leds,
                );
            }
            ActiveEffect::AmbientBacklight => {
                self.drag_hover.reset(cursor_u);
                self.particles.clear();
                self.ambient.step(
                    layout,
                    cfg,
                    &mut self.magic,
                    audio,
                    dt,
                    &mut self.key_colors,
                    &mut self.hardware_leds,
                );
            }
            ActiveEffect::BeatStrobe => {
                self.drag_hover.reset(cursor_u);
                self.particles.clear();
                self.binary_switch.step_beat_strobe(
                    layout,
                    cfg,
                    &mut self.magic,
                    audio,
                    dt,
                    &mut self.key_colors,
                    &mut self.hardware_leds,
                );
            }
            ActiveEffect::TempoFlash => {
                self.drag_hover.reset(cursor_u);
                self.particles.clear();
                self.binary_switch.step_tempo_flash(
                    layout,
                    cfg,
                    &mut self.magic,
                    dt,
                    &mut self.key_colors,
                    &mut self.hardware_leds,
                );
            }
        }
    }

    fn clear_outputs(&mut self) {
        self.key_colors.fill([0, 0, 0]);
        self.hardware_leds.fill([0, 0, 0]);
    }
}

impl Default for EffectEngine {
    fn default() -> Self {
        Self::new()
    }
}

pub(crate) fn scale_rgb(rgb: [u8; 3], scale: f32) -> [u8; 3] {
    let s = scale.clamp(0.0, 1.0);
    [
        (f32::from(rgb[0]) * s).round().clamp(0.0, 255.0) as u8,
        (f32::from(rgb[1]) * s).round().clamp(0.0, 255.0) as u8,
        (f32::from(rgb[2]) * s).round().clamp(0.0, 255.0) as u8,
    ]
}

pub(crate) fn lerp_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        (f32::from(a[0]) + (f32::from(b[0]) - f32::from(a[0])) * t).round() as u8,
        (f32::from(a[1]) + (f32::from(b[1]) - f32::from(a[1])) * t).round() as u8,
        (f32::from(a[2]) + (f32::from(b[2]) - f32::from(a[2])) * t).round() as u8,
    ]
}

pub fn sample_palette(palette: &[[u8; 3]], pos: f32) -> [u8; 3] {
    if palette.is_empty() {
        return [255, 255, 255];
    }
    if palette.len() == 1 {
        return palette[0];
    }
    let len = palette.len() as f32;
    let wrapped = pos.rem_euclid(len);
    let idx0 = (wrapped.floor() as usize) % palette.len();
    let idx1 = (idx0 + 1) % palette.len();
    let t = wrapped.fract();

    lerp_rgb(palette[idx0], palette[idx1], t)
}

pub fn hsv_to_rgb(h_deg: f32, s: f32, v: f32) -> [u8; 3] {
    let h = h_deg.rem_euclid(360.0) / 60.0;
    let s = s.clamp(0.0, 1.0);
    let v = v.clamp(0.0, 1.0);
    let c = v * s;
    let x = c * (1.0 - ((h % 2.0) - 1.0).abs());
    let m = v - c;

    let (r1, g1, b1) = if h < 1.0 {
        (c, x, 0.0)
    } else if h < 2.0 {
        (x, c, 0.0)
    } else if h < 3.0 {
        (0.0, c, x)
    } else if h < 4.0 {
        (0.0, x, c)
    } else if h < 5.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };

    [
        ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}
