use std::ffi::CStr;

use hidapi::HidDevice;

/// Parsed USB HID Report Descriptor and input capabilities describing the actual key clusters
/// exposed by a physical keyboard's firmware.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HardwareLayoutProbe {
    pub parsed_hid_descriptor: bool,
    pub parsed_sysfs_keymap: bool,
    pub has_alpha: bool,
    pub has_f_row: bool,
    pub has_print_scr_pause: bool,
    pub has_nav_cluster: bool,
    pub has_arrows: bool,
    pub has_numpad: bool,
    pub has_iso_key: bool,
    pub has_consumer_dial: bool,
    pub is_laptop_internal: bool,
    pub has_hid_lamp_array: bool,
    pub vendor_rgb_usage_page: Option<u16>,
    pub dmi_chassis_hint: Option<String>,
}

impl HardwareLayoutProbe {
    pub fn merge(&mut self, other: &Self) {
        self.parsed_hid_descriptor |= other.parsed_hid_descriptor;
        self.parsed_sysfs_keymap |= other.parsed_sysfs_keymap;
        self.has_alpha |= other.has_alpha;
        self.has_f_row |= other.has_f_row;
        self.has_print_scr_pause |= other.has_print_scr_pause;
        self.has_nav_cluster |= other.has_nav_cluster;
        self.has_arrows |= other.has_arrows;
        self.has_numpad |= other.has_numpad;
        self.has_iso_key |= other.has_iso_key;
        self.has_consumer_dial |= other.has_consumer_dial;
        self.is_laptop_internal |= other.is_laptop_internal;
        self.has_hid_lamp_array |= other.has_hid_lamp_array;
        if self.vendor_rgb_usage_page.is_none() {
            self.vendor_rgb_usage_page = other.vendor_rgb_usage_page;
        }
        if self.dmi_chassis_hint.is_none() {
            self.dmi_chassis_hint.clone_from(&other.dmi_chassis_hint);
        }
    }

    pub fn probe_hid_device(&mut self, dev: &HidDevice) {
        let mut buf = [0u8; 4096];
        if let Ok(n) = dev.get_report_descriptor(&mut buf)
            && n > 0
        {
            let parsed = parse_hid_report_descriptor(&buf[..n]);
            self.merge(&parsed);
        }
    }

    #[cfg(target_os = "linux")]
    pub fn probe_linux_hid_path(&mut self, dev_path: &CStr) {
        let Ok(path_str) = dev_path.to_str() else {
            return;
        };
        let Some(dev_name) = std::path::Path::new(path_str).file_name().and_then(|s| s.to_str()) else {
            return;
        };
        if !dev_name.starts_with("hidraw") {
            return;
        }

        let sys_dev = std::path::PathBuf::from("/sys/class/hidraw")
            .join(dev_name)
            .join("device");

        if let Ok(desc_bytes) = std::fs::read(sys_dev.join("report_descriptor"))
            && !desc_bytes.is_empty()
        {
            self.merge(&parse_hid_report_descriptor(&desc_bytes));
        }

        if let Ok(entries) = std::fs::read_dir(sys_dev.join("input")) {
            for entry in entries.flatten() {
                if let Ok(cap) = std::fs::read_to_string(entry.path().join("capabilities/key")) {
                    self.merge(&probe_linux_key_bitmask(&cap, false, None));
                }
            }
        }
    }

    #[cfg(not(target_os = "linux"))]
    pub fn probe_linux_hid_path(&mut self, _dev_path: &CStr) {}
}

/// Parses a standard USB HID Report Descriptor byte stream (HID 1.11) and extracts
/// physical keyboard zones, ISO keys, consumer volume dial, and vendor RGB pages.
pub fn parse_hid_report_descriptor(bytes: &[u8]) -> HardwareLayoutProbe {
    let mut probe = HardwareLayoutProbe::default();
    if bytes.is_empty() {
        return probe;
    }
    probe.parsed_hid_descriptor = true;

    let mut page_stack: Vec<u16> = Vec::new();
    let mut usage_page: u16 = 0;
    let mut usage_min: Option<u32> = None;
    let mut usage_max: Option<u32> = None;
    let mut local_usages: Vec<u32> = Vec::new();

    let mut i = 0usize;
    while i < bytes.len() {
        let prefix = bytes[i];
        i += 1;

        // HID Long Item (`0xFE`)
        if prefix == 0xFE {
            if i + 1 >= bytes.len() {
                break;
            }
            let data_len = usize::from(bytes[i]);
            i = i.saturating_add(2 + data_len);
            continue;
        }

        let size_code = prefix & 0x03;
        let data_len = match size_code {
            0 => 0,
            1 => 1,
            2 => 2,
            _ => 4,
        };
        if i + data_len > bytes.len() {
            break;
        }

        let value = read_le_u32(&bytes[i..i + data_len]);
        i += data_len;

        let item_type = (prefix >> 2) & 0x03;
        let tag = (prefix >> 4) & 0x0F;

        match item_type {
            // Main item
            0 => {
                // Input (8), Output (9), Feature (11)
                if matches!(tag, 8 | 9 | 11) {
                    let is_constant = (value & 0x01) != 0;
                    if !is_constant {
                        apply_hid_usages(
                            &mut probe,
                            usage_page,
                            tag,
                            usage_min,
                            usage_max,
                            &local_usages,
                        );
                    }
                }
                usage_min = None;
                usage_max = None;
                local_usages.clear();
            }
            // Global item
            1 => match tag {
                0 => usage_page = (value & 0xFFFF) as u16,
                10 => page_stack.push(usage_page),
                11 => {
                    if let Some(prev) = page_stack.pop() {
                        usage_page = prev;
                    }
                }
                _ => {}
            },
            // Local item
            2 => match tag {
                0 => local_usages.push(value),
                1 => usage_min = Some(value),
                2 => usage_max = Some(value),
                _ => {}
            },
            _ => {}
        }
    }

    probe
}

fn read_le_u32(slice: &[u8]) -> u32 {
    let mut buf = [0u8; 4];
    for (idx, &b) in slice.iter().enumerate() {
        buf[idx] = b;
    }
    u32::from_le_bytes(buf)
}

fn apply_hid_usages(
    probe: &mut HardwareLayoutProbe,
    active_page: u16,
    main_tag: u8,
    usage_min: Option<u32>,
    usage_max: Option<u32>,
    local_usages: &[u32],
) {
    if active_page == 0x59 && matches!(main_tag, 9 | 11) {
        probe.has_hid_lamp_array = true;
    }
    if active_page >= 0xFF00 && matches!(main_tag, 9 | 11) && probe.vendor_rgb_usage_page.is_none() {
        probe.vendor_rgb_usage_page = Some(active_page);
    }

    let mut check_single = |effective_page: u16, usage: u16| {
        if effective_page == 0x07 {
            match usage {
                0x04..=0x1D => probe.has_alpha = true,
                0x3A..=0x45 => probe.has_f_row = true,
                0x46..=0x48 => probe.has_print_scr_pause = true,
                0x49..=0x4E => probe.has_nav_cluster = true,
                0x4F..=0x52 => probe.has_arrows = true,
                0x53..=0x63 => probe.has_numpad = true,
                0x32 | 0x64 => probe.has_iso_key = true,
                _ => {}
            }
        } else if effective_page == 0x0C && matches!(usage, 0xE2 | 0xE9 | 0xEA) {
            probe.has_consumer_dial = true;
        }
    };

    for &raw_u in local_usages {
        if raw_u > 0xFFFF {
            check_single((raw_u >> 16) as u16, (raw_u & 0xFFFF) as u16);
        } else {
            check_single(active_page, raw_u as u16);
        }
    }

    if let (Some(min_u), Some(max_u)) = (usage_min, usage_max) {
        let min_code = (min_u & 0xFFFF) as u16;
        let max_code = (max_u & 0xFFFF) as u16;
        let page = if min_u > 0xFFFF {
            (min_u >> 16) as u16
        } else {
            active_page
        };
        if page == 0x07 && min_code <= max_code {
            let overlaps = |lo: u16, hi: u16| min_code <= hi && max_code >= lo;
            if overlaps(0x04, 0x1D) {
                probe.has_alpha = true;
            }
            if overlaps(0x3A, 0x45) {
                probe.has_f_row = true;
            }
            if overlaps(0x46, 0x48) {
                probe.has_print_scr_pause = true;
            }
            if overlaps(0x49, 0x4E) {
                probe.has_nav_cluster = true;
            }
            if overlaps(0x4F, 0x52) {
                probe.has_arrows = true;
            }
            if overlaps(0x53, 0x63) {
                probe.has_numpad = true;
            }
            if overlaps(0x32, 0x32) || overlaps(0x64, 0x64) {
                probe.has_iso_key = true;
            }
        }
    }
}

/// Decodes a Linux `capabilities/key` hex bitmask string into `HardwareLayoutProbe` zones.
pub fn probe_linux_key_bitmask(
    hex_mask: &str,
    is_laptop_internal: bool,
    chassis_hint: Option<&str>,
) -> HardwareLayoutProbe {
    let mut probe = HardwareLayoutProbe {
        parsed_sysfs_keymap: true,
        is_laptop_internal,
        dmi_chassis_hint: chassis_hint.map(str::to_string),
        ..Default::default()
    };

    let words: Vec<u64> = hex_mask
        .split_whitespace()
        .rev()
        .filter_map(|tok| u64::from_str_radix(tok, 16).ok())
        .collect();

    let has_bit = |code: usize| -> bool {
        let w = code / 64;
        let b = code % 64;
        words.get(w).is_some_and(|word| (word & (1u64 << b)) != 0)
    };

    // Q..P (16..25) + A..L (30..38) + Z..M (44..50) + Space (57)
    probe.has_alpha = has_bit(16) && has_bit(30) && has_bit(44) && has_bit(57);
    // F1..F10 (59..68), F11..F12 (87..88)
    probe.has_f_row = has_bit(59) && has_bit(68) && has_bit(87) && has_bit(88);
    // SysRq/PrtSc (99), ScrollLock (70), Pause (119)
    probe.has_print_scr_pause = has_bit(99) || has_bit(70) || has_bit(119);
    // Insert (110), Home (102), PgUp (104), Delete (111), End (107), PgDn (109)
    probe.has_nav_cluster = has_bit(102) && has_bit(104) && has_bit(111) && has_bit(109);
    // Up (103), Left (105), Right (106), Down (108)
    probe.has_arrows = has_bit(103) && has_bit(105) && has_bit(106) && has_bit(108);
    // NumLock (69), KP7..KP9 (71..73), KP4..KP6 (75..77), KP0 (82)
    probe.has_numpad = has_bit(69) && has_bit(71) && has_bit(75) && has_bit(82);
    // KEY_102ND (86)
    probe.has_iso_key = has_bit(86);
    // KEY_VOLUMEUP (115), KEY_VOLUMEDOWN (114)
    probe.has_consumer_dial = has_bit(114) && has_bit(115);

    probe
}
