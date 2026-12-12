use crate::audio::AudioSnapshot;
use crate::device::layout::KeyboardLayout;
use crate::effects::{ColorMode, EffectConfig, MagicState, hsv_to_rgb, sample_palette, scale_rgb};

/// Tailored binary On/Off + single-color backlight controller effects (`Audio Beat Switch`
/// and `Steady / Tempo Blink`) with clean minimum hold times suitable for slow EC/WMI switches
/// as well as crisp full-deck flashes on RGB hardware.
pub(crate) struct BinarySwitchEffectsState {
    hold_remaining: f32,
    flash_phase: f32,
    pub is_lit: bool,
}

impl BinarySwitchEffectsState {
    pub fn new() -> Self {
        Self {
            hold_remaining: 0.0,
            flash_phase: 0.0,
            is_lit: false,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn step_beat_strobe(
        &mut self,
        layout: &KeyboardLayout,
        cfg: &EffectConfig,
        magic: &mut MagicState,
        audio: &AudioSnapshot,
        dt: f32,
        key_colors: &mut [[u8; 3]],
        hardware_leds: &mut [[u8; 3]; 128],
    ) {
        let bass_react = cfg.reactors.bass.evaluate(audio.bass_level);
        let mid_react = cfg.reactors.mid.evaluate(audio.mid_level);
        let beat_trigger = audio.is_playing
            && (bass_react > 0.04 || audio.beat_pulse > 0.28 || mid_react > 0.35);

        if beat_trigger {
            self.hold_remaining = cfg.strobe_hold_secs.clamp(0.06, 0.50);
        } else {
            self.hold_remaining = (self.hold_remaining - dt).max(0.0);
        }

        self.is_lit = self.hold_remaining > 0.0;
        magic.on_audio(audio, dt, cfg.magic_reactivity);
        magic.step_smooth(dt);

        self.render_uniform(layout, cfg, magic, dt, key_colors, hardware_leds);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn step_tempo_flash(
        &mut self,
        layout: &KeyboardLayout,
        cfg: &EffectConfig,
        magic: &mut MagicState,
        dt: f32,
        key_colors: &mut [[u8; 3]],
        hardware_leds: &mut [[u8; 3]; 128],
    ) {
        let rate_hz = cfg.blink_rate_hz.clamp(0.2, 4.0);
        self.flash_phase = (self.flash_phase + dt * rate_hz) % 1.0;

        let duty = cfg.blink_duty.clamp(0.10, 1.0);
        self.is_lit = duty >= 0.99 || self.flash_phase < duty;

        magic.step_smooth(dt);
        self.render_uniform(layout, cfg, magic, dt, key_colors, hardware_leds);
    }

    fn render_uniform(
        &mut self,
        layout: &KeyboardLayout,
        cfg: &EffectConfig,
        magic: &mut MagicState,
        dt: f32,
        key_colors: &mut [[u8; 3]],
        hardware_leds: &mut [[u8; 3]; 128],
    ) {
        key_colors.fill([0, 0, 0]);
        hardware_leds.fill([0, 0, 0]);

        if !self.is_lit {
            return;
        }

        if cfg.color_mode == ColorMode::Magic {
            magic.target_hue = (magic.target_hue + dt * 42.0 * cfg.magic_reactivity).rem_euclid(360.0);
        }

        let master = cfg.brightness.clamp(0.0, 1.0);
        let deck_w = layout.width_u.max(1.0);

        for (idx, key) in layout.keys.iter().enumerate() {
            let norm_x = (key.center().0 / deck_w).clamp(0.0, 1.0);
            let base = match cfg.color_mode {
                ColorMode::Static => cfg.static_color,
                ColorMode::MultiColor => {
                    let pos = norm_x * (cfg.multi_colors.len().max(1) as f32);
                    sample_palette(&cfg.multi_colors, pos)
                }
                ColorMode::Magic => hsv_to_rgb(
                    (magic.current_hue + norm_x * 40.0).rem_euclid(360.0),
                    magic.current_sat,
                    1.0,
                ),
            };
            let rgb = scale_rgb(base, master);
            key_colors[idx] = rgb;
            hardware_leds[key.led_index] = rgb;
        }
    }
}
