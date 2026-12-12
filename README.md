# Keys Studio

Real-time keyboard RGB and backlight studio written in Rust (`eframe`/`egui`). Supports USB HID per-key RGB keyboards (including EVision V2 `320F:5055` firmware), OS keyboard backlight sysfs nodes (`/sys/class/leds/*kbd_backlight*`), and interactive Screen Preview across dynamically synthesized keyboard layouts on a dedicated 60 Hz background thread.

## Features

- **Autonomous 60 Hz Effect Engine (`src/runner.rs`, `src/effects/`):** Keeps animations and real-time audio reactivity active on a background OS thread even when the window loses focus.
- **Six Built-in Lighting Effects:**
  - `Drag-Hover Glow` — pointer sweep glow with neighbor falloff and hold fade-out (`Pointer`).
  - `Butterfly Equalizer` — center flapping wings plus beat/treble particle bursts synced to Bass/Mid/High cutoff reactors (`Audio`).
  - `Voice Orb + Bass` — center orb driven by real-time neural voice activity (`earshot` minGRU + `nnnoiseless` RNNoise) paired with outer bass beat hits (`Audio`).
  - `Audio Dimming Wave` — smooth deck-wide wave modulated by audio beat energy (`Audio`).
  - `Audio Beat Flash (On/Off)` — binary trigger with configurable hold duration for On/Off hardware (`Audio`).
  - `Steady / Tempo Blink (On/Off)` — steady illumination or configurable Hz/duty periodic blink cycle (`Timed`).
- **Dynamic Keyboard Discovery & Capability Probing (`src/device/`):**
  - Uniquely identifies HID and internal platform keyboards by bus, `VID:PID`, manufacturer, product, serial number, and fingerprint.
  - Parses USB HID Report Descriptors and Linux sysfs keymaps to synthesize matching keyboard layouts (`60%`, `65%`, `75%`, `75% + Knob`, `TKL 80%`, `Compact 96%`, `Full-Size 100%`, plus `ISO`, `Knob`, and `Mac` overrides).
  - Probes hardware capabilities (`BACKLIGHT`, `MODIFIABLE`, `ON_OFF_SWITCH`, `DIMMING`, `RGB_COLOR`, `MULTI_ZONE`, `PER_KEY`, `60HZ_STREAM`) and marks unsupported keyboards or effects in grey with explicit reasons while still allowing Screen Preview.
- **Audio & Voice Pipeline (`src/audio/`):**
  - Supports System Audio Loopback and Microphone via `cpal`, resampling cleanly to 48 kHz stereo.
  - Volume-independent Bass/Mid/High FFT levels (`0..50`) with configurable Cutoff and High threshold cards, plus selectable `Hybrid`, `Earshot`, and `RNNoise` voice models.

## Project Layout

```text
src/
├── lib.rs              # Library module exports
├── main.rs             # Binary entry point (`Keys Studio`)
├── runner.rs           # 60 Hz background effect & device driver loop
├── app/                # Modular egui UI (topbar, effect_rail, inspector, device_view, dock, status_bar, canvas, shell, theme, widgets)
├── audio/              # CPAL capture, 48 kHz converter, FFT + RNNoise/Earshot analyzer
├── device/             # Keyboard identity, HID descriptors, capability probes, EVision HID, sysfs LEDs, layout synthesizer
└── effects/            # EffectEngine and individual effect implementations
tests/
├── audio_tests.rs
├── device_tests.rs
├── effects_tests.rs
├── hardware_and_runner_tests.rs
└── ui_shell_tests.rs
```

## Build & Run

```bash
# Run in release mode
cargo run --release

# Lint & test suite
cargo clippy --all-targets -- -D warnings
cargo test
```

### Linux USB HID Permissions (EVision V2 `320F:5055`)

To control USB HID RGB interfaces without running as `root`, add a `udev` rule such as `/etc/udev/rules.d/99-keys-studio-hid.rules`:

```udev
SUBSYSTEM=="hidraw", ATTRS{idVendor}=="320f", ATTRS{idProduct}=="5055", MODE="0660", TAG+="uaccess"
```

Then reload rules:

```bash
sudo udevadm control --reload-rules && sudo udevadm trigger
```

### Optional Hardware Diagnostic Tests

Physical hardware roundtrip checks are marked `#[ignore]` so `cargo test` runs cleanly without specific devices attached:

```bash
# Requires compatible EVision V2 (320F:5055) HID RGB keyboard attached
cargo test --test hardware_and_runner_tests hardware_probe_and_dynamic_roundtrip -- --ignored --nocapture

# Standalone internal Linux keyboard backlight & sysfs readback check
cargo test --test hardware_and_runner_tests diagnose_internal_keyboard_blinking_and_listen_hardware -- --ignored --nocapture
```
