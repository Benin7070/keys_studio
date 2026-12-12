use std::collections::HashSet;

use evofox_ronin_rgb::device::CapabilityTags;
use evofox_ronin_rgb::device::capabilities::{ColorCapability, probe_keyboard_capabilities};
use evofox_ronin_rgb::device::evision_hid::{REPORT_ID, build_packet, diff_chunks};
use evofox_ronin_rgb::device::hid_desc::{HardwareLayoutProbe, parse_hid_report_descriptor};
use evofox_ronin_rgb::device::keyboard_id::{KeyboardIdentity, linux_keycap_is_qwerty_keyboard};
use evofox_ronin_rgb::device::layout::{
    HardwareLayoutSpec, KeyboardLayout, LayoutPreset, NumpadCluster,
    auto_find_and_synthesize_layout, default_ronin_layout, synthesize_layout,
};
use evofox_ronin_rgb::device::platform_led::{downsample_keys_to_zones, has_lit_keys};

#[test]
fn packet_checksum_matches_evision_v2() {
    let pkt = build_packet(0x03, 0, 7, None);
    assert_eq!(pkt[0], REPORT_ID);
    assert_eq!(pkt[3], 0x03);
    assert_eq!(pkt[4], 7);
    assert_eq!(pkt[1], 0x0A);
    assert_eq!(pkt[2], 0x00);
}

#[test]
fn packet_payload_and_offset_checksum() {
    let data = [0xFFu8, 0x60, 0x00];
    let pkt = build_packet(0x12, 0x0120, 3, Some(&data));
    assert_eq!(pkt[3], 0x12);
    assert_eq!(pkt[4], 3);
    assert_eq!(pkt[5], 0x20);
    assert_eq!(pkt[6], 0x01);
    assert_eq!(&pkt[8..11], &data);
    let expected: u16 = 0x12 + 3 + 0x20 + 0x01 + 0xFF + 0x60;
    assert_eq!(pkt[1], (expected & 0xFF) as u8);
    assert_eq!(pkt[2], (expected >> 8) as u8);
}

#[test]
fn diff_chunks_sends_all_initially_and_only_dirty_later() {
    let mut frame = vec![0u8; 384];
    let all = diff_chunks(&frame, None);
    assert_eq!(all.len(), 7);
    assert_eq!(all[0].0, 0);
    assert_eq!(all[0].1.len(), 56);
    assert_eq!(all[6].0, 336);
    assert_eq!(all[6].1.len(), 48);

    let prev = frame.clone();
    assert!(diff_chunks(&frame, Some(&prev)).is_empty());

    frame[135] = 255;
    let dirty = diff_chunks(&frame, Some(&prev));
    assert_eq!(dirty.len(), 1);
    assert_eq!(dirty[0].0, 112);
    assert_eq!(dirty[0].1.len(), 56);
}

#[test]
fn parses_standard_tkl_hid_report_descriptor_without_numpad() {
    let tkl_desc: &[u8] = &[
        0x05, 0x01, 0x09, 0x06, 0xA1, 0x01, 0x05, 0x07, 0x19, 0xE0, 0x29, 0xE7, 0x15, 0x00, 0x25,
        0x01, 0x75, 0x01, 0x95, 0x08, 0x81, 0x02, 0x19, 0x04, 0x29, 0x52, 0x15, 0x00, 0x25, 0x52,
        0x75, 0x08, 0x95, 0x06, 0x81, 0x00, 0xC0,
    ];

    let p = parse_hid_report_descriptor(tkl_desc);
    assert!(p.parsed_hid_descriptor);
    assert!(p.has_alpha);
    assert!(p.has_f_row);
    assert!(p.has_nav_cluster);
    assert!(p.has_arrows);
    assert!(!p.has_numpad);
    assert!(!p.has_consumer_dial);
}

#[test]
fn parses_compact_60_percent_and_consumer_dial_descriptors() {
    let compact_with_dial: &[u8] = &[
        0x05, 0x01, 0x09, 0x06, 0xA1, 0x01, 0x05, 0x07, 0x19, 0x04, 0x29, 0x39, 0x75, 0x08, 0x95,
        0x06, 0x81, 0x00, 0x05, 0x0C, 0x09, 0xE9, 0x09, 0xEA, 0x75, 0x01, 0x95, 0x02, 0x81, 0x02,
        0x06, 0x1C, 0xFF, 0x09, 0x01, 0x75, 0x08, 0x95, 0x40, 0x91, 0x02, 0xC0,
    ];

    let p = parse_hid_report_descriptor(compact_with_dial);
    assert!(p.has_alpha);
    assert!(!p.has_f_row);
    assert!(!p.has_arrows);
    assert!(!p.has_numpad);
    assert!(p.has_consumer_dial);
    assert_eq!(p.vendor_rgb_usage_page, Some(0xFF1C));
}

#[test]
fn fingerprint_distinguishes_all_five_identity_fields() {
    let base = KeyboardIdentity::from_parts(0x320F, 0x5055, Some("Evision"), Some("RGB Keyboard"), Some("SN-001"));
    let diff_mfg = KeyboardIdentity::from_parts(0x320F, 0x5055, Some("OtherBrand"), Some("RGB Keyboard"), Some("SN-001"));
    let diff_prod = KeyboardIdentity::from_parts(0x320F, 0x5055, Some("Evision"), Some("Other Model"), Some("SN-001"));
    let diff_vid = KeyboardIdentity::from_parts(0x320E, 0x5055, Some("Evision"), Some("RGB Keyboard"), Some("SN-001"));
    let diff_pid = KeyboardIdentity::from_parts(0x320F, 0x5056, Some("Evision"), Some("RGB Keyboard"), Some("SN-001"));
    let diff_ser = KeyboardIdentity::from_parts(0x320F, 0x5055, Some("Evision"), Some("RGB Keyboard"), Some("SN-002"));
    let no_ser = KeyboardIdentity::from_parts(0x320F, 0x5055, Some("Evision"), Some("RGB Keyboard"), None);

    for other in [&diff_mfg, &diff_prod, &diff_vid, &diff_pid, &diff_ser, &no_ser] {
        assert_ne!(
            base.fingerprint, other.fingerprint,
            "changing any identity descriptor must alter the fingerprint"
        );
    }
}

#[test]
fn normalizes_whitespace_and_detects_missing_or_placeholder_serials() {
    let trimmed = KeyboardIdentity::from_parts(
        0x320F,
        0x5055,
        Some("  Evision\0 "),
        Some(" RGB Keyboard  "),
        Some("  "),
    );
    assert_eq!(trimmed.manufacturer.as_deref(), Some("Evision"));
    assert_eq!(trimmed.product.as_deref(), Some("RGB Keyboard"));
    assert_eq!(trimmed.serial_number, None);
    assert!(!trimmed.serial_is_unique);

    let clean = KeyboardIdentity::from_parts(0x320F, 0x5055, Some("Evision"), Some("RGB Keyboard"), None);
    assert_eq!(trimmed.fingerprint, clean.fingerprint);

    let zeros = KeyboardIdentity::from_parts(0x320F, 0x5055, Some("Evision"), Some("RGB Keyboard"), Some("000000000"));
    assert!(!zeros.serial_is_unique);

    let real_serial = KeyboardIdentity::from_parts(0x320F, 0x5055, Some("Evision"), Some("RGB Keyboard"), Some("RONIN-987654"));
    assert!(real_serial.serial_is_unique);
    assert_eq!(real_serial.known_model().map(|m| m.brand), Some("EvoFox"));
    assert_eq!(real_serial.display_name(), "EvoFox Ronin Wired 75%");
}

#[test]
fn length_prefixed_hashing_prevents_field_boundary_collisions() {
    let a = KeyboardIdentity::from_parts(0x1234, 0x5678, Some("AB"), Some("C"), Some("D"));
    let b = KeyboardIdentity::from_parts(0x1234, 0x5678, Some("A"), Some("BC"), Some("D"));
    assert_ne!(a.fingerprint, b.fingerprint);
}

#[test]
fn detects_qwerty_internal_keyboards_and_rejects_buttons_and_hotkeys() {
    assert!(linux_keycap_is_qwerty_keyboard(
        "20000 20 0 0 1500f02100007 ff803078f900d401 feffffdfffcfffff fffffffffffffffe"
    ));

    assert!(!linux_keycap_is_qwerty_keyboard("8000 10000000000000 0"));
    assert!(!linux_keycap_is_qwerty_keyboard(
        "180000 20000 0 4000000000 0 101000700000000 2302400 0 0"
    ));
    assert!(!linux_keycap_is_qwerty_keyboard(
        "2fc800 145200000000 0 10300 49e800000c00 e16800000000f f810000010000ffc"
    ));
    assert!(!linux_keycap_is_qwerty_keyboard("0"));

    let internal_id = KeyboardIdentity::from_parts_with_release(
        0x0001,
        0x0001,
        Some("HP"),
        Some("Victus by HP Gaming Laptop 15-fa1xxx · AT Translated Set 2 keyboard"),
        None,
        0xAB83,
    )
    .with_transport(true, "Internal (i8042/PS2)");

    assert!(internal_id.is_internal);
    assert_eq!(internal_id.transport, "Internal (i8042/PS2)");
    assert_eq!(internal_id.vid_pid_hex(), "0001:0001");
}

#[test]
fn capability_tags_bitwise_requirements_check_all_bits() {
    let ronin_caps = probe_keyboard_capabilities(
        &KeyboardIdentity::from_parts(0x320F, 0x5055, Some("Evision"), Some("RGB Keyboard"), None),
        &HardwareLayoutProbe::default(),
        true,
        true,
        None,
        Some(128),
    );

    assert!(ronin_caps.has_backlight);
    assert!(ronin_caps.is_modifiable);
    assert!(ronin_caps.has_brightness_control);
    assert!(ronin_caps.has_color_control);
    assert_eq!(ronin_caps.granularity, ColorCapability::PerKeyRgb(128));
    assert!(
        ronin_caps
            .tags
            .contains(CapabilityTags::PER_KEY_RGB.union(CapabilityTags::HIGH_RATE_STREAM))
    );

    let no_rgb = probe_keyboard_capabilities(
        &KeyboardIdentity::from_parts(0x046D, 0xC31C, Some("Logitech"), Some("USB Keyboard"), None),
        &HardwareLayoutProbe::default(),
        false,
        false,
        None,
        None,
    );
    assert!(!no_rgb.has_backlight);
    assert!(!no_rgb.is_modifiable);
    assert_eq!(no_rgb.granularity, ColorCapability::None);
}

#[cfg(target_os = "linux")]
#[test]
fn linux_prober_ignores_unverified_hp_zones_and_reports_binary_switch_vs_sysfs_dimming() {
    use evofox_ronin_rgb::device::capabilities::linux_probe;

    let tmp_root = std::env::temp_dir().join(format!(
        "kbd_caps_strict_test_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let omen = tmp_root.join("hp-omen-extra");
    std::fs::create_dir_all(&omen).unwrap();
    std::fs::write(omen.join("brightness"), "0\n").unwrap();
    std::fs::write(omen.join("all_zones"), "000000 000000 000000 000000\n").unwrap();
    for z in 0..8 {
        std::fs::write(omen.join(format!("zone{z}")), "000000\n").unwrap();
    }

    let omen_caps = linux_probe::probe_hp_omen_path(&omen).unwrap();
    assert!(omen_caps.has_backlight);
    assert!(omen_caps.is_modifiable);
    assert!(!omen_caps.has_brightness_control);
    assert!(!omen_caps.has_color_control);
    assert!(omen_caps.tags.contains(CapabilityTags::BINARY_SWITCH));
    assert!(!omen_caps.tags.contains(CapabilityTags::MULTI_ZONE_RGB));
    assert_eq!(omen_caps.granularity, ColorCapability::BinaryOnOff);

    let leds = tmp_root.join("leds/platform::kbd_backlight");
    std::fs::create_dir_all(&leds).unwrap();
    std::fs::write(leds.join("brightness"), "2\n").unwrap();
    std::fs::write(leds.join("max_brightness"), "3\n").unwrap();
    let led_caps = linux_probe::probe_sysfs_leds_dir(&tmp_root.join("leds")).unwrap();
    assert!(led_caps.has_backlight);
    assert!(led_caps.has_brightness_control);
    assert!(!led_caps.has_color_control);
    assert_eq!(led_caps.granularity, ColorCapability::Monochrome);

    let _ = std::fs::remove_dir_all(&tmp_root);
}

fn assert_layout_valid(layout: &KeyboardLayout) {
    assert!(!layout.keys.is_empty());
    let mut seen = HashSet::new();
    for (idx, k) in layout.keys.iter().enumerate() {
        assert!(k.w > 0.0 && k.h > 0.0, "{} key {idx} invalid size", layout.name);
        assert!(
            k.x >= 0.0 && k.x + k.w <= layout.width_u + 0.001,
            "{} key {} ({}) exceeds deck width {}: {}",
            layout.name,
            idx,
            k.label,
            layout.width_u,
            k.x + k.w
        );
        assert!(
            k.y >= 0.0 && k.y + k.h <= layout.height_u + 0.001,
            "{} key {} ({}) exceeds deck height {}: {}",
            layout.name,
            idx,
            k.label,
            layout.height_u,
            k.y + k.h
        );
        assert!(k.led_index < 128, "led_index {} out of range", k.led_index);
        assert!(
            seen.insert(k.led_index),
            "{} duplicate led_index {} on {}",
            layout.name,
            k.led_index,
            k.label
        );
    }

    for (i, a) in layout.keys.iter().enumerate() {
        for b in layout.keys.iter().skip(i + 1) {
            let x_overlap = a.x + 0.001 < b.x + b.w && b.x + 0.001 < a.x + a.w;
            let y_overlap = a.y + 0.001 < b.y + b.h && b.y + 0.001 < a.y + a.h;
            assert!(
                !(x_overlap && y_overlap),
                "{}: keys {} ({:.2},{:.2},{:.2}x{:.2}) and {} ({:.2},{:.2},{:.2}x{:.2}) overlap",
                layout.name,
                a.label,
                a.x,
                a.y,
                a.w,
                a.h,
                b.label,
                b.x,
                b.y,
                b.w,
                b.h
            );
        }
    }
}

#[test]
fn procedural_synthesizer_builds_non_overlapping_valid_layouts_for_all_specs() {
    assert_layout_valid(&default_ronin_layout());

    for preset in LayoutPreset::ALL {
        for iso in [false, true] {
            for knob in [false, true] {
                for mac in [false, true] {
                    let mut spec = HardwareLayoutSpec::from_preset(preset);
                    spec.iso_enter = iso;
                    spec.has_knob = knob;
                    spec.mac_modifiers = mac;
                    let layout = synthesize_layout(
                        spec,
                        format!("{:?}-iso={iso}-knob={knob}", preset),
                        "test".to_string(),
                    );
                    assert_layout_valid(&layout);
                }
            }
        }
    }
}

#[test]
fn auto_layout_finder_synthesizes_from_hid_descriptor_and_sysfs_without_presets() {
    let unknown_75_knob = KeyboardIdentity::from_parts(
        0x258A,
        0x0099,
        Some("CustomBoard"),
        Some("Unknown Gasket Board"),
        Some("CB-42"),
    );
    let probe = HardwareLayoutProbe {
        parsed_hid_descriptor: true,
        has_alpha: true,
        has_f_row: true,
        has_nav_cluster: true,
        has_arrows: true,
        has_numpad: false,
        has_iso_key: true,
        has_consumer_dial: true,
        ..Default::default()
    };

    let layout = auto_find_and_synthesize_layout(&unknown_75_knob, &probe, None);
    assert_layout_valid(&layout);
    assert!(layout.spec.has_knob);
    assert!(layout.spec.iso_enter);
    assert_eq!(layout.spec.numpad, NumpadCluster::None);
    assert!(layout.detection_reason.contains("HID Report Descriptor"));

    let victus_internal = KeyboardIdentity::from_parts(
        0x0001,
        0x0001,
        Some("HP"),
        Some("Victus by HP Gaming Laptop 15-fa1xxx · AT Translated Set 2 keyboard"),
        None,
    );
    let sys_probe = HardwareLayoutProbe {
        parsed_sysfs_keymap: true,
        has_alpha: true,
        has_f_row: true,
        has_nav_cluster: true,
        has_arrows: true,
        has_numpad: true,
        is_laptop_internal: true,
        dmi_chassis_hint: Some("Victus by HP Gaming Laptop 15-fa1xxx".to_string()),
        ..Default::default()
    };
    let laptop_layout = auto_find_and_synthesize_layout(&victus_internal, &sys_probe, None);
    assert_layout_valid(&laptop_layout);
    assert_eq!(laptop_layout.spec.numpad, NumpadCluster::Compact96);
}

#[test]
fn spatial_downsampling_maps_left_center_right_keys_into_distinct_zones() {
    let layout = default_ronin_layout();
    let mut colors = vec![[0, 0, 0]; layout.keys.len()];
    colors[0] = [255, 0, 0];
    let last = layout.keys.len() - 1;
    colors[last] = [0, 0, 255];

    let zones = downsample_keys_to_zones(&layout, &colors, 4);
    assert_eq!(zones.len(), 4);
    assert!(zones[0][0] > 0 && zones[0][2] == 0);
    assert!(zones[3][2] > 0 && zones[3][0] == 0);
}

#[test]
fn binary_switch_detects_lit_low_brightness_blue_and_ignores_black() {
    assert!(!has_lit_keys(&[[0, 0, 0]; 4]));
    assert!(has_lit_keys(&[[0, 0, 51]; 4]));
}
