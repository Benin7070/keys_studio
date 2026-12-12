use std::time::{Duration, Instant};

use evofox_ronin_rgb::audio::AudioSnapshot;
use evofox_ronin_rgb::device::capabilities::{
    ColorCapability, KeyboardCapabilities, probe_keyboard_capabilities,
};
use evofox_ronin_rgb::device::hid_desc::HardwareLayoutProbe;
use evofox_ronin_rgb::device::keyboard_id::KeyboardIdentity;
use evofox_ronin_rgb::device::layout::{
    HardwareLayoutSpec, LayoutPreset, default_ronin_layout, synthesize_layout,
};
use evofox_ronin_rgb::effects::{
    ActiveEffect, BandReactorConfig, ColorMode, EffectConfig, EffectEngine, EffectMatchTier,
};

#[test]
fn master_toggle_off_clears_all_leds() {
    let ronin = default_ronin_layout();
    let mut engine = EffectEngine::new();
    let mut cfg = EffectConfig::default();
    let audio = AudioSnapshot::default();
    let t0 = Instant::now();

    engine.step(&ronin, &cfg, Some((0.2, 0.5)), &audio, t0, 0.016);
    engine.step(
        &ronin,
        &cfg,
        Some((0.6, 0.5)),
        &audio,
        t0 + Duration::from_millis(16),
        0.016,
    );
    assert!(engine.key_colors[0][2] > 0);

    cfg.enabled = false;
    engine.step(
        &ronin,
        &cfg,
        Some((0.8, 0.5)),
        &audio,
        t0 + Duration::from_millis(32),
        0.016,
    );
    assert!(engine.key_colors.iter().all(|&c| c == [0, 0, 0]));
    assert!(engine.hardware_leds.iter().all(|&c| c == [0, 0, 0]));
}

#[test]
fn effect_engine_resizes_dynamically_across_layouts() {
    let mut engine = EffectEngine::new();
    let cfg = EffectConfig {
        active_effect: ActiveEffect::ButterflyEqualizer,
        ..Default::default()
    };
    let audio = AudioSnapshot::default();
    let t0 = Instant::now();

    for (layout, expected_len) in [
        (
            synthesize_layout(
                HardwareLayoutSpec::from_preset(LayoutPreset::Compact60),
                "60%".into(),
                "test".into(),
            ),
            61,
        ),
        (
            synthesize_layout(
                HardwareLayoutSpec::from_preset(LayoutPreset::Tkl80),
                "TKL".into(),
                "test".into(),
            ),
            87,
        ),
        (
            synthesize_layout(
                HardwareLayoutSpec::from_preset(LayoutPreset::FullSize100),
                "Full".into(),
                "test".into(),
            ),
            104,
        ),
        (default_ronin_layout(), 79),
    ] {
        engine.step(&layout, &cfg, None, &audio, t0, 0.016);
        assert_eq!(engine.key_colors.len(), expected_len);
        assert!(
            engine.key_colors.iter().any(|&c| c != [0, 0, 0]),
            "{} should illuminate keys around its dynamic center",
            layout.name
        );
    }
}

#[test]
fn capability_tags_classify_effects_across_hardware_tiers() {
    let per_key = probe_keyboard_capabilities(
        &KeyboardIdentity::from_parts(0x320F, 0x5055, Some("Evision"), Some("Ronin"), None),
        &HardwareLayoutProbe::default(),
        true,
        true,
        None,
        Some(128),
    );
    for eff in ActiveEffect::ALL {
        assert_eq!(eff.evaluate_compatibility(&per_key), EffectMatchTier::NativeHardware);
        assert!(eff.unsupported_reason(&per_key).is_none());
    }

    let bin_caps = KeyboardCapabilities::binary_switch_profile();
    assert_eq!(bin_caps.granularity, ColorCapability::BinaryOnOff);
    assert!(ActiveEffect::BeatStrobe.evaluate_compatibility(&bin_caps).is_hardware_compatible());
    assert!(ActiveEffect::TempoFlash.evaluate_compatibility(&bin_caps).is_hardware_compatible());
    assert!(!ActiveEffect::AmbientBacklight.evaluate_compatibility(&bin_caps).is_hardware_compatible());
    assert!(ActiveEffect::AmbientBacklight.unsupported_reason(&bin_caps).unwrap().contains("binary On/Off"));
    assert!(!ActiveEffect::DragHover.evaluate_compatibility(&bin_caps).is_hardware_compatible());

    let no_rgb = KeyboardCapabilities::default();
    assert!(!ActiveEffect::BeatStrobe.evaluate_compatibility(&no_rgb).is_hardware_compatible());
    assert!(ActiveEffect::DragHover.unsupported_reason(&no_rgb).unwrap().contains("No hardware backlight"));
}

#[test]
fn drag_hover_lights_hovered_brighter_than_neighbors_and_fades_on_hold() {
    let ronin = default_ronin_layout();
    let mut engine = EffectEngine::new();
    let cfg = EffectConfig {
        static_color: [0, 200, 255],
        hold_fade_secs: 0.12,
        ..Default::default()
    };
    let audio = AudioSnapshot::default();
    let t0 = Instant::now();

    engine.step(&ronin, &cfg, Some((5.0, 3.7)), &audio, t0, 0.016);
    engine.step(
        &ronin,
        &cfg,
        Some((6.25, 3.75)),
        &audio,
        t0 + Duration::from_millis(16),
        0.016,
    );
    engine.step(
        &ronin,
        &cfg,
        Some((6.35, 3.75)),
        &audio,
        t0 + Duration::from_millis(32),
        0.016,
    );

    let keys = &ronin.keys;
    let g_idx = keys.iter().position(|k| k.label == "G").unwrap();
    let h_idx = keys.iter().position(|k| k.label == "H").unwrap();
    let esc_idx = keys.iter().position(|k| k.label == "Esc").unwrap();

    assert!(engine.key_colors[g_idx][2] > engine.key_colors[h_idx][2]);
    assert!(engine.key_colors[h_idx][2] > 0);
    assert_eq!(engine.key_colors[esc_idx][2], 0);

    let mut t = t0 + Duration::from_millis(32);
    for _ in 0..25 {
        t += Duration::from_millis(20);
        engine.step(&ronin, &cfg, Some((6.35, 3.75)), &audio, t, 0.02);
    }
    assert_eq!(engine.key_colors[g_idx], [0, 0, 0]);
}

#[test]
fn multicolor_and_magic_produce_transitions() {
    let ronin = default_ronin_layout();
    let mut engine = EffectEngine::new();
    let mut cfg = EffectConfig {
        color_mode: ColorMode::MultiColor,
        ..Default::default()
    };
    let audio = AudioSnapshot::default();
    let keys = &ronin.keys;
    let mut t = Instant::now();
    engine.step(&ronin, &cfg, Some((2.0, 2.7)), &audio, t, 0.016);
    t += Duration::from_millis(16);
    engine.step(&ronin, &cfg, Some((3.0, 2.7)), &audio, t, 0.016);
    let c1 = engine.key_colors[keys.iter().position(|k| k.label == "E").unwrap()];

    for step in 0..10 {
        t += Duration::from_millis(16);
        engine.step(
            &ronin,
            &cfg,
            Some((3.0 + step as f32 * 0.6, 2.7)),
            &audio,
            t,
            0.016,
        );
    }
    let c2 = engine.key_colors[keys.iter().position(|k| k.label == "I").unwrap()];
    assert_ne!(c1, [0, 0, 0]);
    assert_ne!(c2, [0, 0, 0]);
    assert_ne!(c1, c2);

    cfg.color_mode = ColorMode::Magic;
    t += Duration::from_millis(16);
    engine.step(&ronin, &cfg, Some((8.5, 2.7)), &audio, t, 0.016);
    let m1 = engine.key_colors[keys.iter().position(|k| k.label == "I").unwrap()];
    assert!(m1.iter().any(|&v| v > 0));
}

#[test]
fn butterfly_idle_flaps_center_only_and_audio_spreads_particles_to_outer_keys() {
    let ronin = default_ronin_layout();
    let mut engine = EffectEngine::new();
    let cfg = EffectConfig {
        active_effect: ActiveEffect::ButterflyEqualizer,
        ..Default::default()
    };
    let silent = AudioSnapshot::default();
    let mut t = Instant::now();

    engine.step(&ronin, &cfg, None, &silent, t, 0.016);
    let keys = &ronin.keys;
    let h_idx = keys.iter().position(|k| k.label == "H").unwrap();
    let esc_idx = keys.iter().position(|k| k.label == "Esc").unwrap();
    let pgdn_idx = keys.iter().position(|k| k.label == "PgDn").unwrap();
    let r_idx = keys.iter().position(|k| k.label == "R").unwrap();
    let w_idx = keys.iter().position(|k| k.label == "W").unwrap();

    assert!(engine.key_colors[h_idx].iter().any(|&c| c > 0));
    assert!(engine.key_colors[r_idx].iter().any(|&c| c > 0));
    assert_eq!(engine.key_colors[esc_idx], [0, 0, 0]);
    assert_eq!(engine.key_colors[pgdn_idx], [0, 0, 0]);
    assert!(engine.particles.is_empty());

    let wing_snap_a = engine.key_colors[w_idx];
    for _ in 0..35 {
        t += Duration::from_millis(25);
        engine.step(&ronin, &cfg, None, &silent, t, 0.025);
    }
    let wing_snap_b = engine.key_colors[w_idx];
    assert_ne!(wing_snap_a, wing_snap_b, "idle butterfly wings should flap over time");

    let loud = AudioSnapshot {
        high: 0.94,
        bass_level: 45.0,
        mid_level: 40.0,
        high_level: 47.0,
        overall: 0.88,
        left_energy: 0.80,
        right_energy: 0.78,
        beat_pulse: 0.90,
        treble_pulse: 0.85,
        is_playing: true,
        capturing: true,
        ..Default::default()
    };
    for _ in 0..20 {
        t += Duration::from_millis(20);
        engine.step(&ronin, &cfg, None, &loud, t, 0.02);
    }
    assert!(!engine.particles.is_empty(), "audio beat should emit particles");
    assert!(
        engine.key_colors[esc_idx].iter().any(|&c| c > 0)
            || engine.key_colors[pgdn_idx].iter().any(|&c| c > 0),
        "outer perimeter keys should react to sound disturbance/particles"
    );
}

#[test]
fn cutoff_avoids_low_music_and_scales_brightness_across_30_40_50() {
    let r = BandReactorConfig::new(30.0, 40.0);
    assert_eq!(r.evaluate(0.0), 0.0);
    assert_eq!(r.evaluate(25.0), 0.0);
    assert_eq!(r.evaluate(30.0), 0.0);

    let v35 = r.evaluate(35.0);
    let v40 = r.evaluate(40.0);
    let v45 = r.evaluate(45.0);
    let v50 = r.evaluate(50.0);
    assert!(v35 > 0.0 && v35 < v40);
    assert!((v40 - 0.45).abs() < 1e-4);
    assert!(v40 < v45 && v45 < v50);
    assert!((v50 - 1.0).abs() < 1e-4);

    let cfg = EffectConfig {
        active_effect: ActiveEffect::ButterflyEqualizer,
        static_color: [0, 200, 255],
        ..Default::default()
    };

    let sample_at = |bass_lvl: f32, high_lvl: f32| {
        let ronin = default_ronin_layout();
        let mut engine = EffectEngine::new();
        let snap = AudioSnapshot {
            high: high_lvl / 50.0,
            bass_level: bass_lvl,
            mid_level: 10.0,
            high_level: high_lvl,
            overall: 0.5,
            beat_pulse: 0.6,
            treble_pulse: 0.6,
            is_playing: true,
            capturing: true,
            ..Default::default()
        };
        engine.step(&ronin, &cfg, None, &snap, Instant::now(), 0.02);
        let keys = &ronin.keys;
        let h_idx = keys.iter().position(|k| k.label == "H").unwrap();
        let esc_idx = keys.iter().position(|k| k.label == "Esc").unwrap();
        (engine.key_colors[h_idx][2], engine.key_colors[esc_idx][2], engine.particles.len())
    };

    let (b28, esc18, p_low) = sample_at(28.0, 18.0);
    assert_eq!(esc18, 0);
    assert_eq!(p_low, 0);

    let (b35, esc30, _) = sample_at(35.0, 30.0);
    let (b42, esc42, _) = sample_at(42.0, 42.0);
    let (b50, esc50, p_high) = sample_at(50.0, 50.0);
    assert!(p_high > 0);
    assert!(
        b28 < b35 && b35 < b42 && b42 < b50,
        "body brightness should climb with bass level: {b28} < {b35} < {b42} < {b50}"
    );
    assert!(
        esc18 < esc30 && esc30 < esc42 && esc42 < esc50,
        "outer brightness should climb with high level: {esc18} < {esc30} < {esc42} < {esc50}"
    );
}

#[test]
fn voice_expands_center_orb_and_bass_beats_light_outer_keys() {
    let ronin = default_ronin_layout();
    let mut engine = EffectEngine::new();
    let cfg = EffectConfig {
        active_effect: ActiveEffect::VoiceOrbBassOuter,
        static_color: [0, 220, 255],
        ..Default::default()
    };
    let mut t = Instant::now();

    let silent = AudioSnapshot::default();
    engine.step(&ronin, &cfg, None, &silent, t, 0.02);
    let (x0, y0, r_idle, _) = engine.orb_visual();
    let keys = &ronin.keys;
    let esc_idx = keys.iter().position(|k| k.label == "Esc").unwrap();
    let pgdn_idx = keys.iter().position(|k| k.label == "PgDn").unwrap();
    let h_idx = keys.iter().position(|k| k.label == "H").unwrap();
    let d_idx = keys.iter().position(|k| k.label == "D").unwrap();

    assert!(engine.key_colors[h_idx][2] > 0, "center orb should glow");
    assert_eq!(engine.key_colors[esc_idx], [0, 0, 0], "outer Esc dark at rest");
    assert_eq!(engine.key_colors[pgdn_idx], [0, 0, 0], "outer PgDn dark at rest");

    for _ in 0..25 {
        t += Duration::from_millis(20);
        engine.step(&ronin, &cfg, None, &silent, t, 0.02);
    }
    let (x1, y1, _, _) = engine.orb_visual();
    assert!((x1 - x0).abs() > 0.05 || (y1 - y0).abs() > 0.05, "orb should have slight motion");

    let voice_only = AudioSnapshot {
        voice_energy: 0.90,
        voice_level: 45.0,
        voice_prob: 0.92,
        bass_level: 12.0,
        is_playing: true,
        ..Default::default()
    };
    let d_before = engine.key_colors[d_idx][2];
    for _ in 0..15 {
        t += Duration::from_millis(20);
        engine.step(&ronin, &cfg, None, &voice_only, t, 0.02);
    }
    let (_, _, r_voice, _) = engine.orb_visual();
    let d_after = engine.key_colors[d_idx][2];
    assert!(r_voice > r_idle + 1.0, "orb should grow significantly with voice: {r_idle} -> {r_voice}");
    assert!(d_after > d_before, "surrounding mid-inner key D should light up as orb expands");
    assert_eq!(engine.key_colors[esc_idx], [0, 0, 0], "outer keys stay off when bass <= cutoff");

    let bass_hit = AudioSnapshot {
        bass_level: 48.0,
        beat_pulse: 0.95,
        voice_energy: 0.85,
        is_playing: true,
        ..Default::default()
    };
    for _ in 0..5 {
        t += Duration::from_millis(20);
        engine.step(&ronin, &cfg, None, &bass_hit, t, 0.02);
    }
    assert!(engine.key_colors[esc_idx][2] > 100, "bass hit should light outer Esc");
    assert!(engine.key_colors[pgdn_idx][2] > 100, "bass hit should light outer PgDn");
}

#[test]
fn ambient_backlight_illuminates_deck_smoothly_and_boosts_on_audio() {
    let layout = default_ronin_layout();
    let mut engine = EffectEngine::new();
    let cfg = EffectConfig {
        active_effect: ActiveEffect::AmbientBacklight,
        static_color: [0, 200, 255],
        ..Default::default()
    };

    let silent = AudioSnapshot::default();
    engine.step(&layout, &cfg, None, &silent, Instant::now(), 0.02);
    assert!(engine.key_colors.iter().all(|c| c[2] > 0));

    let loud = AudioSnapshot {
        overall: 0.9,
        bass_level: 48.0,
        beat_pulse: 0.95,
        is_playing: true,
        ..Default::default()
    };
    for _ in 0..10 {
        engine.step(&layout, &cfg, None, &loud, Instant::now(), 0.02);
    }
    assert!(engine.key_colors[0][2] > 180);
}

#[test]
fn beat_strobe_snaps_on_on_beat_and_drops_off_after_hold() {
    let layout = default_ronin_layout();
    let mut engine = EffectEngine::new();
    let cfg = EffectConfig {
        active_effect: ActiveEffect::BeatStrobe,
        static_color: [255, 255, 255],
        strobe_hold_secs: 0.12,
        ..Default::default()
    };
    let mut t = Instant::now();

    let quiet = AudioSnapshot::default();
    engine.step(&layout, &cfg, None, &quiet, t, 0.02);
    assert!(engine.key_colors.iter().all(|&c| c == [0, 0, 0]));

    let hit = AudioSnapshot {
        bass_level: 44.0,
        beat_pulse: 0.8,
        is_playing: true,
        ..Default::default()
    };
    t += Duration::from_millis(20);
    engine.step(&layout, &cfg, None, &hit, t, 0.02);
    assert!(engine.key_colors.iter().all(|&c| c == [255, 255, 255]));

    for _ in 0..8 {
        t += Duration::from_millis(25);
        engine.step(&layout, &cfg, None, &quiet, t, 0.025);
    }
    assert!(engine.key_colors.iter().all(|&c| c == [0, 0, 0]));
}

#[test]
fn tempo_flash_supports_steady_and_periodic_blinking() {
    let layout = default_ronin_layout();
    let mut engine = EffectEngine::new();
    let mut cfg = EffectConfig {
        active_effect: ActiveEffect::TempoFlash,
        static_color: [0, 200, 255],
        blink_rate_hz: 1.0,
        blink_duty: 1.0,
        ..Default::default()
    };
    let audio = AudioSnapshot::default();
    let mut t = Instant::now();

    for _ in 0..5 {
        t += Duration::from_millis(50);
        engine.step(&layout, &cfg, None, &audio, t, 0.05);
        assert!(engine.key_colors[0][2] > 0);
    }

    cfg.blink_duty = 0.25;
    let mut saw_on = false;
    let mut saw_off = false;
    for _ in 0..25 {
        t += Duration::from_millis(50);
        engine.step(&layout, &cfg, None, &audio, t, 0.05);
        if engine.key_colors[0][2] > 0 {
            saw_on = true;
        } else {
            saw_off = true;
        }
    }
    assert!(saw_on && saw_off, "tempo flash should alternate on/off cleanly");
}
