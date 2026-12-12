use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::audio::{AudioAnalyzer, AudioSnapshot};
use crate::device::platform_led::PlatformBacklightController;
use crate::device::{
    DeviceStatus, KeyboardDriver, KeyboardLayout, LayoutSelection, default_keyboard_layout,
};
use crate::effects::{EffectConfig, EffectEngine, Particle};

const FRAME_STEP: Duration = Duration::from_millis(16);

#[derive(Debug, Clone)]
pub struct RenderSnapshot {
    pub layout: Arc<KeyboardLayout>,
    pub key_colors: Vec<[u8; 3]>,
    pub particles: Vec<Particle>,
    pub orb_visual: (f32, f32, f32, f32),
    pub magic_preview_rgb: [u8; 3],
    pub magic_hue: f32,
    pub motion_energy: f32,
    pub is_actively_moving: bool,
    pub audio: AudioSnapshot,
}

impl Default for RenderSnapshot {
    fn default() -> Self {
        let layout = default_keyboard_layout();
        let key_len = layout.keys.len();
        Self {
            layout,
            key_colors: vec![[0, 0, 0]; key_len],
            particles: Vec::new(),
            orb_visual: (7.45, 3.25, 1.15, 0.0),
            magic_preview_rgb: [0, 212, 255],
            magic_hue: 195.0,
            motion_energy: 0.0,
            is_actively_moving: false,
            audio: AudioSnapshot::default(),
        }
    }
}

struct RunnerInput {
    config: EffectConfig,
    cursor_u: Option<(f32, f32)>,
    shutdown: bool,
}

/// Runs lighting effects and HID streaming on a dedicated OS thread at 60 Hz,
/// keeping animations and real-time audio reactivity active even when the GUI window
/// loses focus, is minimized, or is throttled by the window compositor.
pub struct EffectRunner {
    input: Arc<(Mutex<RunnerInput>, Condvar)>,
    render_state: Arc<Mutex<RenderSnapshot>>,
    status_handle: Arc<Mutex<DeviceStatus>>,
    driver: Arc<KeyboardDriver>,
    worker: Option<JoinHandle<()>>,
}

impl EffectRunner {
    pub fn start(initial_config: EffectConfig) -> Self {
        let driver = Arc::new(KeyboardDriver::start());
        driver.set_enabled(initial_config.enabled);
        let status_handle = driver.status_handle();
        let audio = AudioAnalyzer::start();

        let input = Arc::new((
            Mutex::new(RunnerInput {
                config: initial_config,
                cursor_u: None,
                shutdown: false,
            }),
            Condvar::new(),
        ));
        let render_state = Arc::new(Mutex::new(RenderSnapshot::default()));

        let input_c = Arc::clone(&input);
        let render_c = Arc::clone(&render_state);
        let driver_c = Arc::clone(&driver);

        let worker = thread::Builder::new()
            .name("rgb-effect-runner".to_string())
            .spawn(move || runner_loop(input_c, render_c, driver_c, audio))
            .expect("failed to spawn effect runner thread");

        Self {
            input,
            render_state,
            status_handle,
            driver,
            worker: Some(worker),
        }
    }

    pub fn update_input(&self, config: &EffectConfig, cursor_u: Option<(f32, f32)>) {
        let (lock, cvar) = &*self.input;
        let mut g = lock.lock().unwrap();
        let wake = g.config.enabled != config.enabled
            || g.config.active_effect != config.active_effect;
        g.config = config.clone();
        g.cursor_u = cursor_u;
        if wake {
            cvar.notify_all();
        }
    }

    pub fn snapshot(&self) -> RenderSnapshot {
        let layout = Arc::clone(&self.status_handle.lock().unwrap().active_layout);
        let mut snap = self.render_state.lock().unwrap().clone();
        if !Arc::ptr_eq(&snap.layout, &layout) {
            snap.layout = Arc::clone(&layout);
            snap.key_colors.resize(layout.keys.len(), [0, 0, 0]);
        }
        snap
    }

    pub fn device_status(&self) -> DeviceStatus {
        self.status_handle.lock().unwrap().clone()
    }

    pub fn set_target_keyboard(&self, fingerprint: Option<String>) {
        self.driver.set_target_keyboard(fingerprint);
    }

    pub fn set_layout_selection(&self, sel: LayoutSelection) {
        self.driver.set_layout_selection(sel);
    }

    pub fn rescan_keyboards(&self) {
        self.driver.rescan();
    }

    pub fn shutdown(&self) {
        let (lock, cvar) = &*self.input;
        let mut g = lock.lock().unwrap();
        g.shutdown = true;
        g.config.enabled = false;
        cvar.notify_all();
    }
}

impl Drop for EffectRunner {
    fn drop(&mut self) {
        self.shutdown();
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

fn runner_loop(
    input: Arc<(Mutex<RunnerInput>, Condvar)>,
    render_state: Arc<Mutex<RenderSnapshot>>,
    driver: Arc<KeyboardDriver>,
    audio: AudioAnalyzer,
) {
    let mut engine = EffectEngine::new();
    let mut platform_led = PlatformBacklightController::new();
    let mut last_tick = Instant::now();

    loop {
        let (shutdown, cfg, cursor_u) = {
            let (lock, cvar) = &*input;
            let mut g = lock.lock().unwrap();
            while !g.config.enabled && !g.shutdown {
                driver.set_enabled(false);
                platform_led.deactivate_and_restore();
                audio.configure(
                    false,
                    g.config.audio_source,
                    g.config.voice_model,
                    g.config.auto_gain,
                    g.config.audio_sensitivity,
                );
                let layout = Arc::clone(&driver.status_handle().lock().unwrap().active_layout);
                let orb_x = layout.visual_center_u.0;
                let orb_y = layout.visual_center_u.1;
                let key_len = layout.keys.len();
                let mut idle = RenderSnapshot {
                    layout,
                    key_colors: vec![[0, 0, 0]; key_len],
                    ..RenderSnapshot::default()
                };
                idle.orb_visual.0 = orb_x;
                idle.orb_visual.1 = orb_y;
                *render_state.lock().unwrap() = idle;
                g = cvar.wait(g).unwrap();
                last_tick = Instant::now();
            }
            (g.shutdown, g.config.clone(), g.cursor_u)
        };

        if shutdown {
            driver.set_enabled(false);
            platform_led.deactivate_and_restore();
            audio.configure(
                false,
                cfg.audio_source,
                cfg.voice_model,
                cfg.auto_gain,
                cfg.audio_sensitivity,
            );
            break;
        }

        let tick_start = Instant::now();
        let dt = tick_start.duration_since(last_tick).as_secs_f32();
        last_tick = tick_start;

        let needs_audio = cfg.active_effect.needs_audio();
        audio.configure(
            needs_audio,
            cfg.audio_source,
            cfg.voice_model,
            cfg.auto_gain,
            cfg.audio_sensitivity,
        );
        let audio_snap = if needs_audio {
            audio.snapshot()
        } else {
            AudioSnapshot::default()
        };

        let (layout, caps) = {
            let status_handle = driver.status_handle();
            let st = status_handle.lock().unwrap();
            (Arc::clone(&st.active_layout), st.capabilities.clone())
        };
        let hw_compat = cfg
            .active_effect
            .evaluate_compatibility(&caps)
            .is_hardware_compatible();

        engine.step(&layout, &cfg, cursor_u, &audio_snap, tick_start, dt);

        if caps.tags.contains(crate::device::CapabilityTags::PER_KEY_RGB) {
            platform_led.deactivate_and_restore();
            driver.set_enabled(hw_compat);
            if hw_compat {
                driver.submit_frame(&engine.hardware_leds);
            }
        } else {
            driver.set_enabled(false);
            platform_led.submit_frame(
                &caps.backend,
                &layout,
                &engine.key_colors,
                cfg.enabled,
                hw_compat,
            );
        }

        {
            let mut snap = render_state.lock().unwrap();
            snap.layout = layout;
            snap.key_colors.clone_from(&engine.key_colors);
            snap.particles.clone_from(&engine.particles);
            snap.orb_visual = engine.orb_visual();
            snap.magic_preview_rgb = engine.current_magic_preview_rgb();
            snap.magic_hue = engine.magic_hue();
            snap.motion_energy = engine.motion_energy();
            snap.is_actively_moving = engine.is_actively_moving();
            snap.audio = audio_snap;
        }

        let elapsed = tick_start.elapsed();
        let wait_time = FRAME_STEP.saturating_sub(elapsed);
        if !wait_time.is_zero() {
            let (lock, cvar) = &*input;
            let guard = lock.lock().unwrap();
            if !guard.shutdown {
                let _ = cvar.wait_timeout(guard, wait_time);
            }
        }
    }
}
