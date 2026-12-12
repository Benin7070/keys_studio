use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use hidapi::{HidApi, HidDevice};

use crate::device::capabilities::{KeyboardCapabilities, probe_keyboard_capabilities};
use crate::device::keyboard_id::{KeyboardIdentity, enumerate_keyboards};
use crate::device::layout::{
    HardwareLayoutSpec, KeyboardLayout, LayoutPreset, auto_find_and_synthesize_layout,
    default_keyboard_layout, evision_75_layout, synthesize_layout,
};

pub const PACKET_SIZE: usize = 64;
pub const HEADER_SIZE: usize = 8;
pub const MAX_PAYLOAD_SIZE: usize = PACKET_SIZE - HEADER_SIZE; // 56 bytes
pub const REPORT_ID: u8 = 0x04;
pub const DEFAULT_MAP_SIZE: usize = 128;

const CMD_READ_CAPABILITIES: u8 = 0x03;
const CMD_READ_CONFIG: u8 = 0x05;
const CMD_SEND_DYNAMIC_COLORS: u8 = 0x12;
const CMD_END_DYNAMIC_COLORS: u8 = 0x13;

/// First unused LED slot in the 8x16 EVision 75% matrix (`6 * 3 = 18`), used by OpenRGB for keepalive.
const BLANK_SPACE_OFFSET: u16 = 6 * 3;
const KEEPALIVE_INTERVAL: Duration = Duration::from_millis(180);
const RECONNECT_INTERVAL: Duration = Duration::from_millis(1000);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutSelection {
    Auto,
    Preset(LayoutPreset),
    Custom(HardwareLayoutSpec),
}

fn build_selected_layout(
    sel: LayoutSelection,
    resolved: &Arc<KeyboardLayout>,
) -> Arc<KeyboardLayout> {
    match sel {
        LayoutSelection::Auto => Arc::clone(resolved),
        LayoutSelection::Preset(LayoutPreset::Compact75Knob) => evision_75_layout(),
        LayoutSelection::Preset(p) => synthesize_layout(
            HardwareLayoutSpec::from_preset(p),
            p.label().to_string(),
            format!("Manual Preset -> {}", p.label()),
        ),
        LayoutSelection::Custom(spec) => synthesize_layout(
            spec,
            format!("Custom · {}", spec.form_factor_badge()),
            format!("Custom Geometry -> {}", spec.form_factor_badge()),
        ),
    }
}

#[derive(Debug, Clone)]
pub struct DetectedKeyboardEntry {
    pub identity: KeyboardIdentity,
    pub form_factor_badge: String,
    pub key_count: usize,
    pub capabilities: KeyboardCapabilities,
}

#[derive(Debug, Clone)]
pub struct DeviceStatus {
    pub connected: bool,
    pub preview_only: bool,
    pub device_name: String,
    pub identity: Option<KeyboardIdentity>,
    pub capabilities: KeyboardCapabilities,
    pub detected_keyboards: Vec<DetectedKeyboardEntry>,
    pub target_fingerprint: Option<String>,
    pub resolved_layout: Arc<KeyboardLayout>,
    pub active_layout: Arc<KeyboardLayout>,
    pub layout_selection: LayoutSelection,
    pub map_size: usize,
    pub dynamic_active: bool,
    pub hardware_mode: Option<u8>,
    pub last_tx_ms: f32,
    pub last_error: Option<String>,
}

impl Default for DeviceStatus {
    fn default() -> Self {
        let initial_layout = default_keyboard_layout();
        Self {
            connected: false,
            preview_only: false,
            device_name: "Scanning HID & internal keyboards...".to_string(),
            identity: None,
            capabilities: KeyboardCapabilities::default(),
            detected_keyboards: Vec::new(),
            target_fingerprint: None,
            resolved_layout: Arc::clone(&initial_layout),
            active_layout: initial_layout,
            layout_selection: LayoutSelection::Auto,
            map_size: DEFAULT_MAP_SIZE,
            dynamic_active: false,
            hardware_mode: None,
            last_tx_ms: 0.0,
            last_error: None,
        }
    }
}

struct SharedCommandState {
    enabled: bool,
    desired_frame: Vec<u8>,
    frame_version: u64,
    target_fingerprint: Option<String>,
    rescan_generation: u64,
    shutdown: bool,
}

/// Thread-safe handle to the background EVision V2 HID worker.
pub struct KeyboardDriver {
    shared: Arc<(Mutex<SharedCommandState>, Condvar)>,
    status: Arc<Mutex<DeviceStatus>>,
    worker: Option<JoinHandle<()>>,
}

impl KeyboardDriver {
    pub fn start() -> Self {
        let shared = Arc::new((
            Mutex::new(SharedCommandState {
                enabled: true,
                desired_frame: vec![0u8; DEFAULT_MAP_SIZE * 3],
                frame_version: 0,
                target_fingerprint: None,
                rescan_generation: 0,
                shutdown: false,
            }),
            Condvar::new(),
        ));
        let status = Arc::new(Mutex::new(DeviceStatus::default()));

        let shared_clone = Arc::clone(&shared);
        let status_clone = Arc::clone(&status);

        let worker = thread::Builder::new()
            .name("evision-hid-worker".to_string())
            .spawn(move || worker_loop(shared_clone, status_clone))
            .expect("failed to spawn HID worker thread");

        Self {
            shared,
            status,
            worker: Some(worker),
        }
    }

    pub fn set_enabled(&self, enabled: bool) {
        let (lock, cvar) = &*self.shared;
        let mut guard = lock.lock().unwrap();
        if guard.enabled != enabled {
            guard.enabled = enabled;
            guard.frame_version = guard.frame_version.wrapping_add(1);
            cvar.notify_all();
        }
    }

    /// Submit a full RGB frame (`led_count` entries indexed by EVision firmware LED index).
    /// Only wakes the HID thread when the buffer actually changes.
    pub fn submit_frame(&self, rgb_by_led_index: &[[u8; 3]]) {
        let (lock, cvar) = &*self.shared;
        let mut guard = lock.lock().unwrap();
        let needed_len = rgb_by_led_index.len() * 3;
        if guard.desired_frame.len() != needed_len {
            guard.desired_frame.resize(needed_len, 0);
        }

        let mut changed = false;
        for (i, &[r, g, b]) in rgb_by_led_index.iter().enumerate() {
            let base = i * 3;
            if guard.desired_frame[base] != r
                || guard.desired_frame[base + 1] != g
                || guard.desired_frame[base + 2] != b
            {
                guard.desired_frame[base] = r;
                guard.desired_frame[base + 1] = g;
                guard.desired_frame[base + 2] = b;
                changed = true;
            }
        }

        if changed {
            guard.frame_version = guard.frame_version.wrapping_add(1);
            cvar.notify_all();
        }
    }

    pub fn status_handle(&self) -> Arc<Mutex<DeviceStatus>> {
        Arc::clone(&self.status)
    }

    pub fn set_target_keyboard(&self, target_fingerprint: Option<String>) {
        let (lock, cvar) = &*self.shared;
        let mut guard = lock.lock().unwrap();
        if guard.target_fingerprint != target_fingerprint {
            guard.target_fingerprint = target_fingerprint.clone();
            guard.rescan_generation = guard.rescan_generation.wrapping_add(1);
            cvar.notify_all();
        }
        self.status.lock().unwrap().target_fingerprint = target_fingerprint;
    }

    pub fn set_layout_selection(&self, layout_selection: LayoutSelection) {
        let mut st = self.status.lock().unwrap();
        st.layout_selection = layout_selection;
        st.active_layout = build_selected_layout(layout_selection, &st.resolved_layout);
    }

    pub fn rescan(&self) {
        let (lock, cvar) = &*self.shared;
        let mut guard = lock.lock().unwrap();
        guard.rescan_generation = guard.rescan_generation.wrapping_add(1);
        cvar.notify_all();
    }
}

impl Drop for KeyboardDriver {
    fn drop(&mut self) {
        {
            let (lock, cvar) = &*self.shared;
            let mut guard = lock.lock().unwrap();
            guard.shutdown = true;
            guard.enabled = false;
            cvar.notify_all();
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

/// Build a 64-byte EVision V2 HID output report packet.
pub fn build_packet(cmd: u8, offset: u16, read_or_write_size: u8, data: Option<&[u8]>) -> [u8; PACKET_SIZE] {
    let mut buf = [0u8; PACKET_SIZE];
    buf[0] = REPORT_ID;
    buf[3] = cmd;
    buf[4] = read_or_write_size;
    buf[5] = (offset & 0xFF) as u8;
    buf[6] = ((offset >> 8) & 0xFF) as u8;

    if let Some(payload) = data {
        let copy_len = payload.len().min(MAX_PAYLOAD_SIZE);
        buf[HEADER_SIZE..HEADER_SIZE + copy_len].copy_from_slice(&payload[..copy_len]);
    }

    let checksum: u16 = buf[3..PACKET_SIZE]
        .iter()
        .map(|&b| u16::from(b))
        .fold(0u16, u16::wrapping_add);
    buf[1] = (checksum & 0xFF) as u8;
    buf[2] = ((checksum >> 8) & 0xFF) as u8;
    buf
}

/// Compute non-empty `(offset, slice)` chunks of at most 56 bytes that differ from `previous`.
/// If `previous` is `None` or a different length, every 56-byte chunk in `current` is emitted.
pub fn diff_chunks<'a>(current: &'a [u8], previous: Option<&[u8]>) -> Vec<(u16, &'a [u8])> {
    let mut chunks = Vec::new();
    let full_send = match previous {
        Some(prev) => prev.len() != current.len(),
        None => true,
    };

    let mut offset = 0usize;
    while offset < current.len() {
        let end = (offset + MAX_PAYLOAD_SIZE).min(current.len());
        let slice = &current[offset..end];
        let dirty = full_send || previous.is_some_and(|prev| prev[offset..end] != *slice);
        if dirty {
            chunks.push((offset as u16, slice));
        }
        offset = end;
    }
    chunks
}

struct ConnectedKeyboard {
    dev: HidDevice,
    map_size: usize,
}

impl ConnectedKeyboard {
    fn query(
        &self,
        cmd: u8,
        offset: u16,
        size: u8,
        idata: Option<&[u8]>,
        odata: Option<&mut [u8]>,
    ) -> Result<usize, String> {
        let req = build_packet(cmd, offset, size, idata);
        let written = self
            .dev
            .write(&req)
            .map_err(|e| format!("HID write failed: {e}"))?;
        if written != PACKET_SIZE {
            return Err(format!("short HID write: {written} bytes"));
        }

        let mut resp = [0u8; PACKET_SIZE];
        let deadline = Instant::now() + Duration::from_millis(300);
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err("HID response timeout".to_string());
            }
            let wait_ms = remaining.as_millis().min(50) as i32;
            let read_len = self
                .dev
                .read_timeout(&mut resp, wait_ms)
                .map_err(|e| format!("HID read failed: {e}"))?;
            if read_len == 0 {
                continue;
            }
            if read_len == PACKET_SIZE
                && resp[0] == REPORT_ID
                && resp[1] == req[1]
                && resp[2] == req[2]
                && resp[3] == cmd
                && resp[5] == req[5]
                && resp[6] == req[6]
            {
                break;
            }
        }

        if resp[7] != 0 {
            return Err(format!("device returned status error {}", resp[7]));
        }

        let rsize = resp[4] as usize;
        if rsize > MAX_PAYLOAD_SIZE {
            return Err(format!("invalid response payload size {rsize}"));
        }

        if let Some(out) = odata {
            let copy_len = out.len().min(rsize);
            out[..copy_len].copy_from_slice(&resp[HEADER_SIZE..HEADER_SIZE + copy_len]);
        }

        Ok(rsize)
    }

    fn read_capabilities(&self) -> Result<usize, String> {
        let mut caps = [0u8; 7];
        let n = self.query(CMD_READ_CAPABILITIES, 0, 7, None, Some(&mut caps))?;
        if n < 7 || caps[0] != 0xAA || caps[1] != 0x55 {
            return Err(format!("unexpected capability header: {:02x?}", &caps[..n]));
        }
        let map_size = caps[5] as usize;
        if map_size == 0 {
            return Err("device reported map_size = 0".to_string());
        }
        Ok(map_size)
    }

    fn read_current_mode(&self) -> Result<u8, String> {
        let mut profile = [0u8; 1];
        self.query(CMD_READ_CONFIG, 0x00, 1, None, Some(&mut profile))?;
        let p = if profile[0] <= 2 { profile[0] } else { 0 };
        let offset = u16::from(p) * 0x40 + 0x01;
        let mut mode_byte = [0u8; 1];
        self.query(CMD_READ_CONFIG, offset, 1, None, Some(&mut mode_byte))?;
        Ok(mode_byte[0])
    }

    fn send_dynamic_diff(&self, frame: &[u8], previous: Option<&[u8]>) -> Result<usize, String> {
        let chunks = diff_chunks(frame, previous);
        let count = chunks.len();
        for (offset, slice) in chunks {
            self.query(
                CMD_SEND_DYNAMIC_COLORS,
                offset,
                slice.len() as u8,
                Some(slice),
                None,
            )?;
        }
        Ok(count)
    }

    fn refresh_dynamic(&self) -> Result<(), String> {
        let zero = [0u8; 1];
        self.query(
            CMD_SEND_DYNAMIC_COLORS,
            BLANK_SPACE_OFFSET,
            1,
            Some(&zero),
            None,
        )?;
        Ok(())
    }

    fn end_dynamic(&self) -> Result<(), String> {
        self.query(CMD_END_DYNAMIC_COLORS, 0, 0, None, None)?;
        Ok(())
    }
}

enum ProbeOutcome {
    HardwareRgb {
        kb: ConnectedKeyboard,
        identity: KeyboardIdentity,
        capabilities: KeyboardCapabilities,
        resolved_layout: Arc<KeyboardLayout>,
        detected: Vec<DetectedKeyboardEntry>,
        hw_mode: Option<u8>,
    },
    SelectedKeyboard {
        identity: KeyboardIdentity,
        capabilities: KeyboardCapabilities,
        resolved_layout: Arc<KeyboardLayout>,
        detected: Vec<DetectedKeyboardEntry>,
        error: Option<String>,
    },
    NoneFound {
        error: String,
        detected: Vec<DetectedKeyboardEntry>,
    },
}

fn probe_and_open_keyboard(target_fingerprint: Option<&str>) -> ProbeOutcome {
    let api = match HidApi::new() {
        Ok(api) => api,
        Err(e) => {
            return ProbeOutcome::NoneFound {
                error: format!("HidApi init failed: {e}"),
                detected: Vec::new(),
            };
        }
    };

    let keyboards = enumerate_keyboards(&api);
    let detected: Vec<DetectedKeyboardEntry> = keyboards
        .iter()
        .map(|k| {
            let probed = auto_find_and_synthesize_layout(&k.identity, &k.hardware_probe, None);
            let capabilities = probe_keyboard_capabilities(
                &k.identity,
                &k.hardware_probe,
                k.is_supported_rgb(),
                k.is_supported_rgb(),
                None,
                None,
            );
            DetectedKeyboardEntry {
                identity: k.identity.clone(),
                form_factor_badge: probed.spec.form_factor_badge(),
                key_count: probed.keys.len(),
                capabilities,
            }
        })
        .collect();

    let matching_keyboards: Vec<_> = match target_fingerprint {
        Some(target_fp) => keyboards
            .iter()
            .filter(|k| k.identity.matches_fingerprint(target_fp))
            .collect(),
        None => keyboards.iter().collect(),
    };

    let mut rgb_open_error: Option<String> = None;

    for keyboard in matching_keyboards.iter().copied().filter(|k| k.is_supported_rgb()) {
        for ep in keyboard.prioritized_rgb_endpoints() {
            match api.open_path(&ep.path) {
                Ok(dev) => {
                    let mut identity = keyboard.identity.clone();
                    identity.enrich_from_hid_device(&dev);
                    let mut probe = keyboard.hardware_probe.clone();
                    probe.probe_hid_device(&dev);

                    let mut kb = ConnectedKeyboard {
                        dev,
                        map_size: DEFAULT_MAP_SIZE,
                    };
                    match kb.read_capabilities() {
                        Ok(map_size) => {
                            kb.map_size = map_size;
                            let hw_mode = kb.read_current_mode().ok();
                            let resolved_layout =
                                auto_find_and_synthesize_layout(&identity, &probe, Some(map_size));
                            let capabilities = probe_keyboard_capabilities(
                                &identity,
                                &probe,
                                true,
                                true,
                                None,
                                Some(map_size),
                            );
                            return ProbeOutcome::HardwareRgb {
                                kb,
                                identity,
                                capabilities,
                                resolved_layout,
                                detected,
                                hw_mode,
                            };
                        }
                        Err(e) => {
                            rgb_open_error = Some(e);
                        }
                    }
                }
                Err(e) => {
                    rgb_open_error = Some(format!("HID open permission/error: {e}"));
                }
            }
        }
    }

    if let Some(first_match) = matching_keyboards.first().copied() {
        let mut identity = first_match.identity.clone();
        let mut probe = first_match.hardware_probe.clone();
        if let Some(ep) = first_match.endpoints.first()
            && let Ok(dev) = api.open_path(&ep.path)
        {
            identity.enrich_from_hid_device(&dev);
            probe.probe_hid_device(&dev);
        }
        let capabilities = probe_keyboard_capabilities(
            &identity,
            &probe,
            first_match.is_supported_rgb(),
            false,
            rgb_open_error.as_deref(),
            None,
        );
        let resolved_layout = auto_find_and_synthesize_layout(&identity, &probe, None);
        return ProbeOutcome::SelectedKeyboard {
            identity,
            capabilities,
            resolved_layout,
            detected,
            error: rgb_open_error,
        };
    }

    let error = match target_fingerprint {
        Some(fp) => format!("Selected keyboard ({fp}) not connected"),
        None => "No HID or internal keyboards detected".to_string(),
    };
    ProbeOutcome::NoneFound { error, detected }
}

fn worker_loop(
    shared: Arc<(Mutex<SharedCommandState>, Condvar)>,
    status: Arc<Mutex<DeviceStatus>>,
) {
    let mut device: Option<ConnectedKeyboard> = None;
    let mut dynamic_active = false;
    let mut last_sent_frame: Option<Vec<u8>> = None;
    let mut last_sent_version: u64 = u64::MAX;
    let mut last_rescan_generation: u64 = 0;
    let mut last_tx_time = Instant::now();

    loop {
        // Snapshot shared state before performing I/O.
        let (shutdown, enabled, desired_frame, frame_version, target_fingerprint, rescan_generation) = {
            let (lock, cvar) = &*shared;
            let mut guard = lock.lock().unwrap();

            if guard.shutdown {
                (
                    true,
                    false,
                    Vec::new(),
                    guard.frame_version,
                    guard.target_fingerprint.clone(),
                    guard.rescan_generation,
                )
            } else if device.is_none() || guard.rescan_generation != last_rescan_generation {
                (
                    false,
                    guard.enabled,
                    guard.desired_frame.clone(),
                    guard.frame_version,
                    guard.target_fingerprint.clone(),
                    guard.rescan_generation,
                )
            } else if !guard.enabled && !dynamic_active {
                let wait_res = cvar.wait_timeout(guard, Duration::from_millis(500)).unwrap();
                guard = wait_res.0;
                (
                    guard.shutdown,
                    guard.enabled,
                    guard.desired_frame.clone(),
                    guard.frame_version,
                    guard.target_fingerprint.clone(),
                    guard.rescan_generation,
                )
            } else if guard.enabled && dynamic_active && guard.frame_version == last_sent_version {
                let until_keepalive = KEEPALIVE_INTERVAL.saturating_sub(last_tx_time.elapsed());
                if !until_keepalive.is_zero() {
                    let wait_res = cvar.wait_timeout(guard, until_keepalive).unwrap();
                    guard = wait_res.0;
                }
                (
                    guard.shutdown,
                    guard.enabled,
                    guard.desired_frame.clone(),
                    guard.frame_version,
                    guard.target_fingerprint.clone(),
                    guard.rescan_generation,
                )
            } else {
                (
                    guard.shutdown,
                    guard.enabled,
                    guard.desired_frame.clone(),
                    guard.frame_version,
                    guard.target_fingerprint.clone(),
                    guard.rescan_generation,
                )
            }
        };

        if shutdown {
            if let Some(kb) = device.as_ref()
                && dynamic_active
            {
                let _ = kb.end_dynamic();
            }
            break;
        }

        if rescan_generation != last_rescan_generation {
            last_rescan_generation = rescan_generation;
            if let Some(kb) = device.take()
                && dynamic_active
            {
                let _ = kb.end_dynamic();
            }
            dynamic_active = false;
            last_sent_frame = None;
            last_sent_version = u64::MAX;
        }

        if device.is_none() {
            match probe_and_open_keyboard(target_fingerprint.as_deref()) {
                ProbeOutcome::HardwareRgb {
                    kb,
                    identity,
                    capabilities,
                    resolved_layout,
                    detected,
                    hw_mode,
                } => {
                    let map_size = kb.map_size;
                    device = Some(kb);
                    dynamic_active = false;
                    last_sent_frame = None;
                    last_sent_version = u64::MAX;

                    let mut st = status.lock().unwrap();
                    st.connected = true;
                    st.preview_only = false;
                    st.device_name = identity.display_name();
                    st.identity = Some(identity);
                    st.capabilities = capabilities;
                    st.detected_keyboards = detected;
                    st.resolved_layout = Arc::clone(&resolved_layout);
                    st.active_layout = build_selected_layout(st.layout_selection, &resolved_layout);
                    st.map_size = map_size;
                    st.dynamic_active = false;
                    st.hardware_mode = hw_mode;
                    st.last_error = None;
                }
                ProbeOutcome::SelectedKeyboard {
                    identity,
                    capabilities,
                    resolved_layout,
                    detected,
                    error,
                } => {
                    {
                        let mut st = status.lock().unwrap();
                        st.connected = false;
                        st.preview_only = !capabilities.is_modifiable;
                        st.device_name = identity.display_name();
                        st.identity = Some(identity);
                        st.capabilities = capabilities;
                        st.detected_keyboards = detected;
                        st.resolved_layout = Arc::clone(&resolved_layout);
                        st.active_layout =
                            build_selected_layout(st.layout_selection, &resolved_layout);
                        st.dynamic_active = false;
                        st.hardware_mode = None;
                        st.last_error = error;
                    }
                    let (lock, cvar) = &*shared;
                    let guard = lock.lock().unwrap();
                    if !guard.shutdown && guard.rescan_generation == last_rescan_generation {
                        let _ = cvar.wait_timeout(guard, RECONNECT_INTERVAL);
                    }
                }
                ProbeOutcome::NoneFound { error, detected } => {
                    {
                        let mut st = status.lock().unwrap();
                        st.connected = false;
                        st.preview_only = false;
                        st.identity = None;
                        st.capabilities = KeyboardCapabilities::default();
                        st.detected_keyboards = detected;
                        st.dynamic_active = false;
                        st.last_error = Some(error);
                    }
                    let (lock, cvar) = &*shared;
                    let guard = lock.lock().unwrap();
                    if !guard.shutdown && guard.rescan_generation == last_rescan_generation {
                        let _ = cvar.wait_timeout(guard, RECONNECT_INTERVAL);
                    }
                }
            }
            continue;
        }

        let kb = device.as_ref().unwrap();
        if !enabled {
            if dynamic_active {
                match kb.end_dynamic() {
                    Ok(()) => {
                        dynamic_active = false;
                        last_sent_frame = None;
                        last_sent_version = frame_version;
                        let mut st = status.lock().unwrap();
                        st.dynamic_active = false;
                        st.last_error = None;
                    }
                    Err(err) => {
                        device = None;
                        dynamic_active = false;
                        last_sent_frame = None;
                        let mut st = status.lock().unwrap();
                        st.connected = false;
                        st.dynamic_active = false;
                        st.last_error = Some(err);
                    }
                }
            }
            continue;
        }

        // Fit frame to the keyboard's reported map_size * 3 bytes.
        let target_len = kb.map_size * 3;
        let mut frame = desired_frame;
        if frame.len() != target_len {
            frame.resize(target_len, 0);
        }

        if !dynamic_active || frame_version != last_sent_version {
            let t0 = Instant::now();
            let prev_slice = if dynamic_active {
                last_sent_frame.as_deref()
            } else {
                None
            };
            match kb.send_dynamic_diff(&frame, prev_slice) {
                Ok(chunks_sent) => {
                    let elapsed_ms = t0.elapsed().as_secs_f32() * 1000.0;
                    dynamic_active = true;
                    last_sent_frame = Some(frame);
                    last_sent_version = frame_version;
                    last_tx_time = Instant::now();

                    let mut st = status.lock().unwrap();
                    st.dynamic_active = true;
                    if chunks_sent > 0 {
                        st.last_tx_ms = elapsed_ms;
                    }
                    st.last_error = None;
                }
                Err(err) => {
                    device = None;
                    dynamic_active = false;
                    last_sent_frame = None;
                    let mut st = status.lock().unwrap();
                    st.connected = false;
                    st.dynamic_active = false;
                    st.last_error = Some(err);
                }
            }
        } else if last_tx_time.elapsed() >= KEEPALIVE_INTERVAL {
            match kb.refresh_dynamic() {
                Ok(()) => {
                    last_tx_time = Instant::now();
                    let mut st = status.lock().unwrap();
                    st.last_error = None;
                }
                Err(err) => {
                    device = None;
                    dynamic_active = false;
                    last_sent_frame = None;
                    let mut st = status.lock().unwrap();
                    st.connected = false;
                    st.dynamic_active = false;
                    st.last_error = Some(err);
                }
            }
        }
    }
}

/// Performs a direct hardware capability + dynamic-color roundtrip against an attached
/// EVision V2 (320F:5055) keyboard and immediately restores hardware-controlled RGB.
pub fn verify_hardware_dynamic_roundtrip() -> Result<(), String> {
    let ProbeOutcome::HardwareRgb {
        kb,
        identity,
        resolved_layout,
        hw_mode,
        ..
    } = probe_and_open_keyboard(None)
    else {
        return Err("expected compatible EVision V2 hardware RGB keyboard".to_string());
    };
    println!(
        "Connected: {} (fp={}, layout={}), map_size={}, hw_mode={:?}",
        identity.display_name(),
        identity.fingerprint,
        resolved_layout.name,
        kb.map_size,
        hw_mode
    );
    if kb.map_size != DEFAULT_MAP_SIZE {
        return Err(format!("expected map_size={DEFAULT_MAP_SIZE}, got {}", kb.map_size));
    }

    let frame = [255u8, 96, 0].repeat(kb.map_size);
    let chunks = kb.send_dynamic_diff(&frame, None)?;
    if chunks != 7 {
        return Err(format!("expected 7 HID chunks, sent {chunks}"));
    }
    kb.refresh_dynamic()?;
    kb.end_dynamic()?;
    Ok(())
}
