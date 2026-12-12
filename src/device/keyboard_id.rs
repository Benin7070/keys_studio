use std::ffi::CString;

use hidapi::{BusType, DeviceInfo, HidApi, HidDevice};

use crate::device::hid_desc::HardwareLayoutProbe;
use crate::device::layout::LayoutPreset;

pub const EVISION_VID: u16 = 0x320F;
pub const EVISION_75_PID: u16 = 0x5055;
pub const EVISION_USAGE_PAGE: u16 = 0xFF1C;
pub const EVISION_INTERFACE: i32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RgbProtocol {
    EvisionV2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KnownKeyboardModel {
    pub vendor_id: u16,
    pub product_id: u16,
    pub brand: &'static str,
    pub model_name: &'static str,
    pub protocol: RgbProtocol,
    pub rgb_usage_page: u16,
    pub rgb_interface: i32,
    pub preset: LayoutPreset,
}

const KNOWN_KEYBOARDS: [KnownKeyboardModel; 1] = [KnownKeyboardModel {
    vendor_id: EVISION_VID,
    product_id: EVISION_75_PID,
    brand: "EVision",
    model_name: "V2 75% RGB",
    protocol: RgbProtocol::EvisionV2,
    rgb_usage_page: EVISION_USAGE_PAGE,
    rgb_interface: EVISION_INTERFACE,
    preset: LayoutPreset::Compact75Knob,
}];

/// Persistent hardware identity derived from a keyboard's USB/HID or platform/PS2 descriptors:
/// manufacturer, product name, VID, PID, and serial number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyboardIdentity {
    pub vendor_id: u16,
    pub product_id: u16,
    pub manufacturer: Option<String>,
    pub product: Option<String>,
    pub serial_number: Option<String>,
    pub release_number: u16,
    pub serial_is_unique: bool,
    pub is_internal: bool,
    pub transport: &'static str,
    /// Deterministic hardware ID (`<vid:04x>:<pid:04x>:<16-hex-digest>`).
    pub fingerprint: String,
}

impl KeyboardIdentity {
    pub fn from_parts(
        vendor_id: u16,
        product_id: u16,
        manufacturer: Option<&str>,
        product: Option<&str>,
        serial_number: Option<&str>,
    ) -> Self {
        Self::from_parts_with_release(vendor_id, product_id, manufacturer, product, serial_number, 0)
    }

    pub fn from_parts_with_release(
        vendor_id: u16,
        product_id: u16,
        manufacturer: Option<&str>,
        product: Option<&str>,
        serial_number: Option<&str>,
        release_number: u16,
    ) -> Self {
        let manufacturer = normalize_descriptor(manufacturer);
        let product = normalize_descriptor(product);
        let serial_number = normalize_descriptor(serial_number);
        let serial_is_unique = is_unique_serial(serial_number.as_deref());
        let fingerprint = compute_fingerprint(
            vendor_id,
            product_id,
            manufacturer.as_deref(),
            product.as_deref(),
            serial_number.as_deref(),
        );

        Self {
            vendor_id,
            product_id,
            manufacturer,
            product,
            serial_number,
            release_number,
            serial_is_unique,
            is_internal: false,
            transport: "HID",
            fingerprint,
        }
    }

    pub fn with_transport(mut self, is_internal: bool, transport: &'static str) -> Self {
        self.is_internal = is_internal;
        self.transport = transport;
        self
    }

    pub fn from_hid_info(info: &DeviceInfo) -> Self {
        let mut id = Self::from_parts_with_release(
            info.vendor_id(),
            info.product_id(),
            info.manufacturer_string(),
            info.product_string(),
            info.serial_number(),
            info.release_number(),
        );
        let (is_internal, transport) = infer_hid_origin(info.bus_type(), &id);
        id.is_internal = is_internal;
        id.transport = transport;
        id
    }

    /// Fills any missing USB descriptor fields directly from an open `HidDevice`
    /// (on some OS HID backends, strings omitted during enumeration succeed once opened).
    pub fn enrich_from_hid_device(&mut self, dev: &HidDevice) {
        let mut changed = false;

        if self.manufacturer.is_none()
            && let Ok(Some(mfg)) = dev.get_manufacturer_string()
            && let Some(clean) = normalize_descriptor(Some(&mfg))
        {
            self.manufacturer = Some(clean);
            changed = true;
        }
        if self.product.is_none()
            && let Ok(Some(prod)) = dev.get_product_string()
            && let Some(clean) = normalize_descriptor(Some(&prod))
        {
            self.product = Some(clean);
            changed = true;
        }
        if self.serial_number.is_none()
            && let Ok(Some(ser)) = dev.get_serial_number_string()
            && let Some(clean) = normalize_descriptor(Some(&ser))
        {
            self.serial_number = Some(clean);
            self.serial_is_unique = is_unique_serial(self.serial_number.as_deref());
            changed = true;
        }

        if changed {
            self.fingerprint = compute_fingerprint(
                self.vendor_id,
                self.product_id,
                self.manufacturer.as_deref(),
                self.product.as_deref(),
                self.serial_number.as_deref(),
            );
        }
    }

    pub fn vid_pid_hex(&self) -> String {
        format!("{:04X}:{:04X}", self.vendor_id, self.product_id)
    }

    pub fn known_model(&self) -> Option<&'static KnownKeyboardModel> {
        KNOWN_KEYBOARDS
            .iter()
            .find(|m| m.vendor_id == self.vendor_id && m.product_id == self.product_id)
    }

    pub fn display_name(&self) -> String {
        if let Some(model) = self.known_model() {
            return format!("{} {}", model.brand, model.model_name);
        }
        match (&self.manufacturer, &self.product) {
            (Some(mfg), Some(prod)) if !prod.to_ascii_lowercase().contains(&mfg.to_ascii_lowercase()) => {
                format!("{mfg} {prod}")
            }
            (_, Some(prod)) => prod.clone(),
            (Some(mfg), None) => format!("{mfg} Keyboard ({})", self.vid_pid_hex()),
            (None, None) => format!("HID Keyboard ({})", self.vid_pid_hex()),
        }
    }

    pub fn serial_display(&self) -> &str {
        self.serial_number.as_deref().unwrap_or("None")
    }

    pub fn matches_fingerprint(&self, target: &str) -> bool {
        self.fingerprint.eq_ignore_ascii_case(target.trim())
    }
}

#[derive(Debug, Clone)]
pub struct KeyboardEndpoint {
    pub path: CString,
    pub interface_number: i32,
    pub usage_page: u16,
    pub usage: u16,
}

#[derive(Debug, Clone)]
pub struct DiscoveredKeyboard {
    pub identity: KeyboardIdentity,
    pub known_model: Option<&'static KnownKeyboardModel>,
    pub hardware_probe: HardwareLayoutProbe,
    pub endpoints: Vec<KeyboardEndpoint>,
}

impl DiscoveredKeyboard {
    pub fn is_supported_rgb(&self) -> bool {
        if let Some(model) = self.known_model {
            return self.endpoints.iter().any(|ep| {
                ep.usage_page == model.rgb_usage_page || ep.interface_number == model.rgb_interface
            });
        }
        self.identity.vendor_id == EVISION_VID
            && self.endpoints.iter().any(|ep| ep.usage_page == EVISION_USAGE_PAGE)
    }

    pub fn prioritized_rgb_endpoints(&self) -> Vec<&KeyboardEndpoint> {
        let (target_up, target_iface) = self
            .known_model
            .map(|m| (m.rgb_usage_page, m.rgb_interface))
            .unwrap_or((EVISION_USAGE_PAGE, EVISION_INTERFACE));

        let mut primary = Vec::new();
        let mut fallback = Vec::new();
        for ep in &self.endpoints {
            if ep.usage_page == target_up {
                primary.push(ep);
            } else if ep.interface_number == target_iface {
                fallback.push(ep);
            }
        }
        primary.extend(fallback);
        primary
    }

    fn has_keyboard_or_rgb_usage(&self) -> bool {
        self.known_model.is_some()
            || self.endpoints.iter().any(|ep| {
                (ep.usage_page == 0x01 && ep.usage == 0x06)
                    || ep.usage_page == EVISION_USAGE_PAGE
            })
    }
}

/// Enumerates physical keyboards currently attached over HID and system/platform buses
/// (including built-in laptop internal keyboards), grouping multiple HID interfaces
/// belonging to the same physical keyboard identity.
pub fn enumerate_keyboards(api: &HidApi) -> Vec<DiscoveredKeyboard> {
    struct PendingEntry {
        identity: KeyboardIdentity,
        known_model: Option<&'static KnownKeyboardModel>,
        hardware_probe: HardwareLayoutProbe,
        endpoints: Vec<KeyboardEndpoint>,
    }

    let mut groups: Vec<PendingEntry> = Vec::new();

    for info in api.device_list() {
        let identity = KeyboardIdentity::from_hid_info(info);
        let endpoint = KeyboardEndpoint {
            path: info.path().to_owned(),
            interface_number: info.interface_number(),
            usage_page: info.usage_page(),
            usage: info.usage(),
        };
        let mut ep_probe = HardwareLayoutProbe {
            is_laptop_internal: identity.is_internal,
            ..Default::default()
        };
        ep_probe.probe_linux_hid_path(info.path());

        // Group interfaces sharing the exact hardware identity unless the same `(interface, usage_page, usage)`
        // slot is already occupied (which indicates a second identical serial-less physical keyboard).
        let existing = groups.iter_mut().find(|g| {
            g.identity.fingerprint == identity.fingerprint
                && !g.endpoints.iter().any(|ep| {
                    ep.interface_number == endpoint.interface_number
                        && ep.usage_page == endpoint.usage_page
                        && ep.usage == endpoint.usage
                })
        });

        if let Some(group) = existing {
            group.hardware_probe.merge(&ep_probe);
            group.endpoints.push(endpoint);
        } else {
            let known_model = identity.known_model();
            groups.push(PendingEntry {
                identity,
                known_model,
                hardware_probe: ep_probe,
                endpoints: vec![endpoint],
            });
        }
    }

    let mut keyboards: Vec<DiscoveredKeyboard> = groups
        .into_iter()
        .map(|g| DiscoveredKeyboard {
            identity: g.identity,
            known_model: g.known_model,
            hardware_probe: g.hardware_probe,
            endpoints: g.endpoints,
        })
        .filter(DiscoveredKeyboard::has_keyboard_or_rgb_usage)
        .collect();

    #[cfg(target_os = "linux")]
    linux_internal::append_internal_keyboards(&mut keyboards);

    // Put supported RGB keyboards first, then sort deterministically by external/internal, name, and fingerprint.
    keyboards.sort_by(|a, b| {
        b.is_supported_rgb()
            .cmp(&a.is_supported_rgb())
            .then_with(|| a.identity.is_internal.cmp(&b.identity.is_internal))
            .then_with(|| a.identity.display_name().cmp(&b.identity.display_name()))
            .then_with(|| a.identity.fingerprint.cmp(&b.identity.fingerprint))
    });

    keyboards
}

fn infer_hid_origin(bus: BusType, id: &KeyboardIdentity) -> (bool, &'static str) {
    let combined = format!(
        "{} {}",
        id.manufacturer.as_deref().unwrap_or(""),
        id.product.as_deref().unwrap_or("")
    )
    .to_ascii_lowercase();
    let looks_internal = combined.contains("internal keyboard")
        || combined.contains("apple internal")
        || combined.contains("built-in")
        || combined.contains("type cover");

    match bus {
        BusType::I2c => (true, "Internal (I2C HID)"),
        BusType::Spi => (true, "Internal (SPI HID)"),
        BusType::Bluetooth => (false, "Bluetooth HID"),
        BusType::Usb => {
            if looks_internal {
                (true, "Internal (USB HID)")
            } else {
                (false, "USB HID")
            }
        }
        BusType::Unknown => (looks_internal, if looks_internal { "Internal HID" } else { "HID" }),
    }
}

#[cfg(target_os = "linux")]
mod linux_internal {
    use std::fs;
    use std::path::Path;

    use super::{DiscoveredKeyboard, KeyboardIdentity, normalize_descriptor};
    use crate::device::hid_desc::probe_linux_key_bitmask;

    const BUS_ISA: u16 = 0x0010;
    const BUS_I8042: u16 = 0x0011;
    const BUS_I2C: u16 = 0x0018;
    const BUS_HOST: u16 = 0x0019;
    const BUS_SPI: u16 = 0x001C;

    pub fn append_internal_keyboards(keyboards: &mut Vec<DiscoveredKeyboard>) {
        let Ok(entries) = fs::read_dir("/sys/class/input") else {
            return;
        };

        let (dmi_vendor, dmi_product, dmi_serial) = read_dmi_host_info();

        for entry in entries.flatten() {
            let fname = entry.file_name();
            let fname_str = fname.to_string_lossy();
            if !fname_str.starts_with("input") {
                continue;
            }
            let path = entry.path();
            if let Some(kb) = parse_sysfs_internal_keyboard(
                &path,
                dmi_vendor.as_deref(),
                dmi_product.as_deref(),
                dmi_serial.as_deref(),
            ) {
                let duplicate = keyboards.iter().any(|existing| {
                    existing.identity.fingerprint == kb.identity.fingerprint
                        || (!existing.endpoints.is_empty()
                            && existing.identity.vendor_id == kb.identity.vendor_id
                            && existing.identity.product_id == kb.identity.product_id
                            && kb.identity.vendor_id > 0x0001)
                });
                if !duplicate {
                    keyboards.push(kb);
                }
            }
        }
    }

    fn parse_sysfs_internal_keyboard(
        input_dir: &Path,
        dmi_vendor: Option<&str>,
        dmi_product: Option<&str>,
        dmi_serial: Option<&str>,
    ) -> Option<DiscoveredKeyboard> {
        let bustype = read_hex_u16(&input_dir.join("id/bustype"))?;
        let transport = match bustype {
            BUS_I8042 => "Internal (i8042/PS2)",
            BUS_I2C => "Internal (I2C)",
            BUS_SPI => "Internal (SPI)",
            BUS_ISA => "Internal (ISA)",
            BUS_HOST => "Internal (Platform)",
            _ => return None, // Skip USB (0x0003), Bluetooth (0x0005), Virtual (0x0000), etc.
        };

        let keycaps = fs::read_to_string(input_dir.join("capabilities/key")).ok()?;
        let hardware_probe = probe_linux_key_bitmask(&keycaps, true, dmi_product);
        if !hardware_probe.has_alpha {
            return None;
        }

        let vid = read_hex_u16(&input_dir.join("id/vendor")).unwrap_or(0);
        let pid = read_hex_u16(&input_dir.join("id/product")).unwrap_or(0);
        let version = read_hex_u16(&input_dir.join("id/version")).unwrap_or(0);

        let raw_name = fs::read_to_string(input_dir.join("name")).ok();
        let clean_name = normalize_descriptor(raw_name.as_deref())?;
        let raw_uniq = fs::read_to_string(input_dir.join("uniq")).ok();
        let clean_uniq = normalize_descriptor(raw_uniq.as_deref());

        let product = match dmi_product {
            Some(host_model)
                if !clean_name
                    .to_ascii_lowercase()
                    .contains(&host_model.to_ascii_lowercase()) =>
            {
                format!("{host_model} · {clean_name}")
            }
            _ => clean_name,
        };

        let manufacturer = dmi_vendor.unwrap_or("Internal Controller");
        let serial = clean_uniq.as_deref().or(dmi_serial);

        let identity = KeyboardIdentity::from_parts_with_release(
            vid,
            pid,
            Some(manufacturer),
            Some(&product),
            serial,
            version,
        )
        .with_transport(true, transport);

        let known_model = identity.known_model();
        Some(DiscoveredKeyboard {
            identity,
            known_model,
            hardware_probe,
            endpoints: Vec::new(),
        })
    }

    fn read_hex_u16(path: &Path) -> Option<u16> {
        let s = fs::read_to_string(path).ok()?;
        u16::from_str_radix(s.trim(), 16).ok()
    }

    fn read_dmi_host_info() -> (Option<String>, Option<String>, Option<String>) {
        let sys_vendor = fs::read_to_string("/sys/class/dmi/id/sys_vendor")
            .ok()
            .or_else(|| fs::read_to_string("/sys/class/dmi/id/board_vendor").ok());
        let product_name = fs::read_to_string("/sys/class/dmi/id/product_name").ok();
        let product_serial = fs::read_to_string("/sys/class/dmi/id/product_serial").ok();
        (
            normalize_descriptor(sys_vendor.as_deref()),
            normalize_descriptor(product_name.as_deref()),
            normalize_descriptor(product_serial.as_deref()),
        )
    }
}

pub fn linux_keycap_is_qwerty_keyboard(hex_mask: &str) -> bool {
    crate::device::hid_desc::probe_linux_key_bitmask(hex_mask, false, None).has_alpha
}

fn normalize_descriptor(raw: Option<&str>) -> Option<String> {
    let s = raw?;
    let cleaned: String = s
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .to_string();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

fn is_unique_serial(serial: Option<&str>) -> bool {
    let Some(s) = serial else {
        return false;
    };
    if s.is_empty() || s.bytes().all(|b| b == b'0') {
        return false;
    }
    let lower = s.to_ascii_lowercase();
    !matches!(lower.as_str(), "none" | "n/a" | "na" | "null" | "unknown")
}

fn fnv1a_bytes(hash: &mut u64, bytes: &[u8]) {
    const FNV_PRIME: u64 = 0x0100_0000_01b3;
    for &b in bytes {
        *hash ^= u64::from(b);
        *hash = hash.wrapping_mul(FNV_PRIME);
    }
}

fn fnv1a_opt(hash: &mut u64, tag: u8, val: Option<&str>) {
    fnv1a_bytes(hash, &[tag]);
    match val {
        Some(s) => {
            fnv1a_bytes(hash, &[1]);
            fnv1a_bytes(hash, &(s.len() as u32).to_le_bytes());
            fnv1a_bytes(hash, s.as_bytes());
        }
        None => fnv1a_bytes(hash, &[0]),
    }
}

/// Computes a cross-process, cross-OS deterministic hardware fingerprint using 64-bit FNV-1a
/// over length-prefixed VID, PID, manufacturer, product, and serial number fields.
fn compute_fingerprint(
    vid: u16,
    pid: u16,
    manufacturer: Option<&str>,
    product: Option<&str>,
    serial_number: Option<&str>,
) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    fnv1a_bytes(&mut hash, &vid.to_le_bytes());
    fnv1a_bytes(&mut hash, &pid.to_le_bytes());
    fnv1a_opt(&mut hash, 1, manufacturer);
    fnv1a_opt(&mut hash, 2, product);
    fnv1a_opt(&mut hash, 3, serial_number);

    format!("{vid:04x}:{pid:04x}:{hash:016x}")
}
