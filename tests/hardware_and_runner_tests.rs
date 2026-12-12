use std::thread;
use std::time::{Duration, Instant};

use evofox_ronin_rgb::device::evision_hid::verify_hardware_dynamic_roundtrip;
use evofox_ronin_rgb::effects::{ActiveEffect, EffectConfig};
use evofox_ronin_rgb::runner::EffectRunner;

#[test]
fn background_runner_ticks_effects_without_gui_calls() {
    let cfg = EffectConfig {
        enabled: true,
        active_effect: ActiveEffect::VoiceOrbBassOuter,
        ..Default::default()
    };
    let runner = EffectRunner::start(cfg);

    thread::sleep(Duration::from_millis(60));
    let snap1 = runner.snapshot();
    thread::sleep(Duration::from_millis(180));
    let snap2 = runner.snapshot();

    assert!(
        snap1.key_colors.iter().any(|&c| c != [0, 0, 0]),
        "background runner should illuminate center orb autonomously"
    );
    assert_ne!(
        snap1.orb_visual, snap2.orb_visual,
        "background runner should keep animating orb motion without UI updates"
    );
}

#[test]
#[ignore = "requires physical EvoFox Ronin (320F:5055) keyboard connected"]
fn hardware_probe_and_dynamic_roundtrip() {
    verify_hardware_dynamic_roundtrip().expect("EvoFox Ronin dynamic RGB roundtrip failed");
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "standalone hardware diagnostic for internal keyboard blinking & sysfs readback"]
fn diagnose_internal_keyboard_blinking_and_listen_hardware() {
    use std::fs;
    use std::os::unix::fs::MetadataExt;
    use std::path::Path;

    use hidapi::HidApi;

    use evofox_ronin_rgb::audio::AudioSnapshot;
    use evofox_ronin_rgb::device::capabilities::{LightingBackendKind, probe_keyboard_capabilities};
    use evofox_ronin_rgb::device::keyboard_id::enumerate_keyboards;
    use evofox_ronin_rgb::device::layout::auto_find_and_synthesize_layout;
    use evofox_ronin_rgb::device::platform_led::{
        PlatformBacklightController, average_deck_luminance, has_lit_keys,
    };
    use evofox_ronin_rgb::effects::EffectEngine;

    let api = HidApi::new().expect("HidApi init");
    let keyboards = enumerate_keyboards(&api);
    println!("=== Detected Keyboards ({}) ===", keyboards.len());
    for kb in &keyboards {
        println!(
            " - {} | internal={} | transport={} | fp={}",
            kb.identity.display_name(),
            kb.identity.is_internal,
            kb.identity.transport,
            kb.identity.fingerprint
        );
    }

    let internal = keyboards
        .iter()
        .find(|k| k.identity.is_internal)
        .expect("no internal keyboard detected");
    let caps = probe_keyboard_capabilities(
        &internal.identity,
        &internal.hardware_probe,
        internal.is_supported_rgb(),
        false,
        None,
        None,
    );
    println!(
        "\n=== Selected Internal Keyboard Capabilities ===\nname={}\nsummary={}\ntags={:?}\nbackend={:?}",
        internal.identity.display_name(),
        caps.summary,
        caps.tags.tag_names(),
        caps.backend
    );

    let compat = ActiveEffect::TempoFlash.evaluate_compatibility(&caps);
    let unsupported_why = ActiveEffect::TempoFlash.unsupported_reason(&caps);
    println!(
        "TempoFlash compatibility: {:?} (hw_compat={}, why={:?})",
        compat,
        compat.is_hardware_compatible(),
        unsupported_why
    );

    let brightness_path = match &caps.backend {
        LightingBackendKind::LinuxHpOmenBinarySwitch { brightness_path } => brightness_path.clone(),
        LightingBackendKind::LinuxSysfsLed { led_path, .. } => led_path.join("brightness"),
        other => panic!("unexpected internal backend: {other:?}"),
    };

    let initial_hw = fs::read_to_string(&brightness_path).ok();
    let initial_mtime = fs::metadata(&brightness_path)
        .ok()
        .map(|m| (m.mtime(), m.mtime_nsec()));
    println!(
        "Initial hardware state at {}: val={:?}, mtime={:?}",
        brightness_path.display(),
        initial_hw.as_deref().map(str::trim),
        initial_mtime
    );

    let layout = auto_find_and_synthesize_layout(&internal.identity, &internal.hardware_probe, None);
    let mut engine = EffectEngine::new();
    let mut ctrl = PlatformBacklightController::new();
    let cfg = EffectConfig {
        enabled: true,
        active_effect: ActiveEffect::TempoFlash,
        blink_rate_hz: 2.0,
        blink_duty: 0.50,
        ..Default::default()
    };
    let audio = AudioSnapshot::default();

    println!("\n=== Stepping TempoFlash Effect (2.0 Hz, 50% duty) & Listening to Hardware ===");
    let t_start = Instant::now();
    let mut last = t_start;
    for step_idx in 0..16 {
        thread::sleep(Duration::from_millis(50));
        let now = Instant::now();
        let dt = now.duration_since(last).as_secs_f32();
        last = now;

        engine.step(&layout, &cfg, None, &audio, now, dt);
        let avg_lum = average_deck_luminance(&engine.key_colors);
        let lit = has_lit_keys(&engine.key_colors);

        ctrl.submit_frame(&caps.backend, &layout, &engine.key_colors, true, true);

        let hw_val = fs::read_to_string(&brightness_path)
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|e| format!("ERR:{e}"));
        let hw_mtime = fs::metadata(&brightness_path)
            .map(|m| (m.mtime(), m.mtime_nsec()))
            .ok();
        let all_zones_val = Path::new("/sys/devices/platform/hp-omen-extra/all_zones")
            .exists()
            .then(|| fs::read_to_string("/sys/devices/platform/hp-omen-extra/all_zones").ok())
            .flatten()
            .map(|s| s.trim().to_string());

        println!(
            "step={step_idx:02} t={:>4}ms | effect_lit={:<5} avg_lum={:.3} | hw_read={:?} mtime={:?} | all_zones={:?}",
            t_start.elapsed().as_millis(),
            lit,
            avg_lum,
            hw_val,
            hw_mtime,
            all_zones_val
        );
    }

    ctrl.deactivate_and_restore();
    println!(
        "Restored hardware state -> {:?} (expect {:?})",
        fs::read_to_string(&brightness_path)
            .ok()
            .as_deref()
            .map(str::trim),
        initial_hw.as_deref().map(str::trim)
    );
}
