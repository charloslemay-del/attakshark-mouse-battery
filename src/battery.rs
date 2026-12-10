use serde::Serialize;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr::{null, null_mut};
use std::thread;
use std::time::Duration;
use winreg::enums::HKEY_LOCAL_MACHINE;
use winreg::RegKey;

use windows_sys::Win32::Devices::HumanInterfaceDevice::{
    HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetFeature, HidD_GetPreparsedData,
    HidD_GetProductString, HidD_SetFeature, HidP_GetCaps, HIDD_ATTRIBUTES, HIDP_CAPS,
    HIDP_STATUS_SUCCESS,
};
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, HANDLE,
    INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows_sys::Win32::System::IO::{CancelIo, GetOverlappedResult, OVERLAPPED};

const HID_CLASS_KEY: &str =
    r"SYSTEM\CurrentControlSet\Control\DeviceClasses\{4d1e55b2-f16f-11cf-88cb-001111000030}";

const BEKEN_VID: u16 = 0x1D57;
const DRIVERCORE_VID: u16 = 0x373E;
const COMPX_VIDS: [u16; 2] = [0x3554, 0x25A7];
const KNOWN_VIDS: [u16; 4] = [0x1D57, 0x373E, 0x3554, 0x25A7];
const KNOWN_WIRED_PIDS: [u16; 4] = [0x2125, 0xFA55, 0xFA57, 0xFA65];

#[derive(Clone, Debug, PartialEq, Eq)]
enum Family {
    Beken,
    DriverCore,
    CompX,
    Generic,
}

#[derive(Clone, Debug)]
struct HidDevice {
    path: String,
    sub_lower: String,
    family: Family,
    model: String,
    connection_type: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct BatteryInfo {
    pub success: bool,
    pub connected: bool,
    pub model: String,
    pub connection_type: Option<String>,
    pub percentage: Option<u8>,
    pub charging: bool,
    pub source: String,
    pub status: String,
    pub detail: String,
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

fn open_hid(path: &str, access: u32, overlapped: bool) -> Option<HANDLE> {
    let wpath = to_wide(path);
    let flags = if overlapped { FILE_FLAG_OVERLAPPED } else { 0 };
    let h = unsafe {
        CreateFileW(
            wpath.as_ptr(),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            null(),
            OPEN_EXISTING,
            flags,
            null_mut(),
        )
    };
    if h == INVALID_HANDLE_VALUE || h.is_null() {
        None
    } else {
        Some(h)
    }
}

fn get_hid_info(h: HANDLE) -> (u16, u16, String) {
    let mut attr = HIDD_ATTRIBUTES {
        Size: std::mem::size_of::<HIDD_ATTRIBUTES>() as u32,
        VendorID: 0,
        ProductID: 0,
        VersionNumber: 0,
    };
    let (vid, pid) = unsafe {
        if HidD_GetAttributes(h, &mut attr) != 0 {
            (attr.VendorID, attr.ProductID)
        } else {
            (0, 0)
        }
    };

    let mut buf = [0u16; 128];
    let name = unsafe {
        if HidD_GetProductString(h, buf.as_mut_ptr() as *mut _, (buf.len() * 2) as u32) != 0 {
            let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            String::from_utf16_lossy(&buf[..len]).trim().to_string()
        } else {
            String::new()
        }
    };

    (vid, pid, name)
}

fn format_model_name(vid: u16, raw_name: &str) -> String {
    let clean = raw_name.trim();
    let lower = clean.to_lowercase();
    let is_generic = matches!(
        lower.as_str(),
        "" | "2.4g wireless device" | "wireless gaming mouse" | "gaming mouse" | "usb receiver"
    );
    if !is_generic {
        if lower.contains("attack") {
            return clean.to_string();
        }
        return format!("Attack Shark {}", clean);
    }
    if vid == DRIVERCORE_VID {
        return "Attack Shark (DriverCore)".to_string();
    }
    if COMPX_VIDS.contains(&vid) {
        return "Attack Shark (CompX)".to_string();
    }
    "Attack Shark Mouse".to_string()
}

fn infer_connection_type(pid: u16, raw_name: &str) -> String {
    if KNOWN_WIRED_PIDS.contains(&pid) || raw_name.to_lowercase().contains("wired") {
        "Wired USB".to_string()
    } else {
        "2.4G Wireless".to_string()
    }
}

fn find_attack_shark_devices() -> Vec<HidDevice> {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let Ok(base) = hklm.open_subkey(HID_CLASS_KEY) else {
        return Vec::new();
    };

    let mut found = Vec::new();
    for sub_name in base.enum_keys().flatten() {
        let sub_lower = sub_name.to_lowercase();
        let is_known_vid = KNOWN_VIDS
            .iter()
            .any(|v| sub_lower.contains(&format!("vid_{:04x}", v)));
        if !is_known_vid && !sub_lower.contains("col") {
            continue;
        }

        let path = sub_name.replace("##?#", "\\\\?\\");
        let is_col03 = sub_lower.contains("col03");
        let access = if is_col03 {
            GENERIC_READ
        } else {
            GENERIC_READ | GENERIC_WRITE
        };

        let Some(h) = open_hid(&path, access, false).or_else(|| open_hid(&path, GENERIC_READ, false))
        else {
            continue;
        };

        let (vid, pid, raw_name) = get_hid_info(h);
        unsafe {
            CloseHandle(h);
        }

        let lower_name = raw_name.to_lowercase();
        let is_named_as =
            lower_name.contains("attack shark") || lower_name.contains("attackshark");
        if !KNOWN_VIDS.contains(&vid) && !is_named_as {
            continue;
        }

        let family = if vid == BEKEN_VID {
            Family::Beken
        } else if vid == DRIVERCORE_VID {
            Family::DriverCore
        } else if COMPX_VIDS.contains(&vid) {
            Family::CompX
        } else {
            Family::Generic
        };

        found.push(HidDevice {
            path,
            sub_lower,
            family,
            model: format_model_name(vid, &raw_name),
            connection_type: infer_connection_type(pid, &raw_name),
        });
    }

    found.sort_by_key(|d| {
        let conn_rank = if d.connection_type == "Wired USB" { 0 } else { 1 };
        let col_rank = if d.sub_lower.contains("col04") {
            0
        } else if d.sub_lower.contains("col03") {
            1
        } else {
            2
        };
        (conn_rank, col_rank)
    });

    found
}

/// Battery status the mouse pushes on its own (unsolicited input report).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BatteryEvent {
    /// Raw status byte: 1 = on battery, 2 = full, 3 = charging.
    pub status: u8,
    pub percentage: u8,
    pub charging: bool,
    pub full: bool,
}

/// Parses the mouse's own battery report: `[id, ?, 0x40|0x41, status, pct]`
/// (same layout the attack-shark-x11-driver uses). Status must be 1, 2 or 3.
pub fn parse_battery_event(pkt: &[u8]) -> Option<BatteryEvent> {
    if pkt.len() < 5 || !(pkt[2] == 0x40 || pkt[2] == 0x41) {
        return None;
    }
    let status = pkt[3];
    if !(1..=3).contains(&status) {
        return None;
    }
    Some(BatteryEvent {
        status,
        percentage: pkt[4].min(100),
        charging: status == 3,
        full: status == 2,
    })
}

fn parse_beken_packet(pkt: &[u8]) -> (bool, Option<u8>) {
    if pkt.len() < 5 {
        return (false, None);
    }
    // X11SE / newer X11: [0x03, 0x07, pct, flag, 0x0C]
    if pkt[0] == 0x03 && pkt[1] == 0x07 && pkt[4] == 0x0C {
        return (pkt[3] != 0, Some(pkt[2].min(100)));
    }
    // Unsolicited battery event: [id, ?, 0x40|0x41, status, pct]
    if let Some(ev) = parse_battery_event(pkt) {
        return (ev.charging, Some(ev.percentage));
    }
    // 10%-step event: [0x85, 0x60, step(1..10), 0x00]
    let start = if pkt[0] == 0x85 {
        Some(0)
    } else if pkt[1] == 0x85 {
        Some(1)
    } else {
        None
    };
    if let Some(s) = start {
        if pkt.len() >= s + 4 {
            let cmd = pkt[s + 1];
            let val = ((pkt[s + 3] as u16) << 8) | (pkt[s + 2] as u16);
            if cmd == 0x60 && (1..=10).contains(&val) {
                return (false, Some((val * 10) as u8));
            }
        }
    }
    (false, None)
}

/// The HID collection the mouse sends its battery events on.
#[derive(Clone, Debug)]
pub struct EventDevice {
    pub path: String,
    pub model: String,
    pub connection_type: String,
    input_len: usize,
}

fn hid_caps(h: HANDLE) -> Option<HIDP_CAPS> {
    unsafe {
        let mut pp: isize = 0;
        if HidD_GetPreparsedData(h, &mut pp) == 0 {
            return None;
        }
        let mut caps: HIDP_CAPS = std::mem::zeroed();
        let ok = HidP_GetCaps(pp, &mut caps) == HIDP_STATUS_SUCCESS;
        HidD_FreePreparsedData(pp);
        ok.then_some(caps)
    }
}

/// Finds the MI_02 collection with usage page 0x000A on a Beken (VID 0x1D57) mouse or dongle.
/// Wired is preferred over the dongle when both are present.
pub fn find_event_device() -> Option<EventDevice> {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let base = hklm.open_subkey(HID_CLASS_KEY).ok()?;
    let mut found = Vec::new();
    for sub_name in base.enum_keys().flatten() {
        let sub_lower = sub_name.to_lowercase();
        if !sub_lower.contains(&format!("vid_{:04x}", BEKEN_VID)) || !sub_lower.contains("mi_02") {
            continue;
        }
        let path = sub_name.replace("##?#", "\\\\?\\");
        // Access 0: enough for attributes and caps, never touches the device's data.
        let Some(h) = open_hid(&path, 0, false) else {
            continue;
        };
        let caps = hid_caps(h);
        let (vid, pid, raw_name) = get_hid_info(h);
        unsafe { CloseHandle(h) };
        let Some(caps) = caps else { continue };
        if vid != BEKEN_VID || caps.UsagePage != 0x000A {
            continue;
        }
        found.push(EventDevice {
            path,
            model: format_model_name(vid, &raw_name),
            connection_type: infer_connection_type(pid, &raw_name),
            input_len: (caps.InputReportByteLength as usize).max(5),
        });
    }
    found.sort_by_key(|d| if d.connection_type == "Wired USB" { 0 } else { 1 });
    found.into_iter().next()
}

/// Opens the event collection read-only and blocks reading input reports, calling
/// `on_event` for each battery event. `on_event` returns false to stop.
/// Returns Ok(()) when stopped or when `deadline` passes, Err on open failure,
/// read error, or disconnect.
pub fn listen_battery_events(
    dev: &EventDevice,
    deadline: Option<std::time::Instant>,
    mut on_event: impl FnMut(BatteryEvent, &[u8]) -> bool,
) -> Result<(), String> {
    let h = open_hid(&dev.path, GENERIC_READ, true)
        .ok_or_else(|| format!("could not open event collection (error {})", unsafe { GetLastError() }))?;
    let h_event = unsafe { CreateEventW(null(), 1, 0, null()) };
    if h_event.is_null() {
        unsafe { CloseHandle(h) };
        return Err("CreateEvent failed".into());
    }
    let mut buf = vec![0u8; dev.input_len];
    let result = loop {
        let mut rb: u32 = 0;
        let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
        ov.hEvent = h_event;
        let ok = unsafe { ReadFile(h, buf.as_mut_ptr(), buf.len() as u32, &mut rb, &mut ov) };
        if ok == 0 {
            let err = unsafe { GetLastError() };
            if err != ERROR_IO_PENDING {
                break Err(format!("ReadFile failed (error {err})"));
            }
            // Wait in slices so a deadline can end the read.
            let done = loop {
                if unsafe { WaitForSingleObject(h_event, 500) } == WAIT_OBJECT_0 {
                    break true;
                }
                if deadline.is_some_and(|d| std::time::Instant::now() >= d) {
                    break false;
                }
            };
            if !done {
                unsafe {
                    CancelIo(h);
                    GetOverlappedResult(h, &ov, &mut rb, 1);
                }
                break Ok(());
            }
            if unsafe { GetOverlappedResult(h, &ov, &mut rb, 0) } == 0 {
                break Err(format!("read failed (error {})", unsafe { GetLastError() }));
            }
        }
        let pkt = &buf[..rb as usize];
        if let Some(ev) = parse_battery_event(pkt) {
            if !on_event(ev, pkt) {
                break Ok(());
            }
        }
        if deadline.is_some_and(|d| std::time::Instant::now() >= d) {
            break Ok(());
        }
    };
    unsafe {
        CloseHandle(h_event);
        CloseHandle(h);
    }
    result
}

/// Builds a BatteryInfo from a mouse-sent event.
pub fn event_to_info(dev: &EventDevice, ev: &BatteryEvent) -> BatteryInfo {
    let status = if ev.charging {
        "Charging"
    } else if ev.full {
        "Full"
    } else {
        "On Battery"
    };
    BatteryInfo {
        success: true,
        connected: true,
        model: dev.model.clone(),
        connection_type: Some(dev.connection_type.clone()),
        percentage: Some(ev.percentage),
        charging: ev.charging,
        source: "event".to_string(),
        status: status.to_string(),
        detail: "Battery report sent by the mouse".to_string(),
    }
}

/// Waits up to `timeout` for one battery event (used by the CLI).
pub fn wait_for_battery_event(timeout: Duration) -> Option<BatteryInfo> {
    let dev = find_event_device()?;
    let mut got = None;
    let _ = listen_battery_events(&dev, Some(std::time::Instant::now() + timeout), |ev, _| {
        got = Some(ev);
        false
    });
    got.map(|ev| event_to_info(&dev, &ev))
}

fn read_single_input_report(path: &str, len: usize, timeout_ms: u32) -> Option<Vec<u8>> {
    let h = open_hid(path, GENERIC_READ, true)?;
    let h_event = unsafe { CreateEventW(null(), 1, 0, null()) };
    if h_event.is_null() {
        unsafe { CloseHandle(h) };
        return None;
    }

    let mut result = None;
    let mut buf = vec![0u8; len];
    let mut rb: u32 = 0;
    let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
    ov.hEvent = h_event;

    unsafe {
        let ok = ReadFile(h, buf.as_mut_ptr(), len as u32, &mut rb, &mut ov);
        if ok != 0 {
            buf.truncate(rb as usize);
            result = Some(buf);
        } else if GetLastError() == ERROR_IO_PENDING {
            if WaitForSingleObject(h_event, timeout_ms) == WAIT_OBJECT_0 {
                if GetOverlappedResult(h, &ov, &mut rb, 0) != 0 {
                    buf.truncate(rb as usize);
                    result = Some(buf);
                }
            } else {
                CancelIo(h);
            }
        }
        CloseHandle(h_event);
        CloseHandle(h);
    }
    result
}

fn query_beken_hid(col4_path: &str, col3_path: Option<&str>) -> (bool, Option<u8>) {
    let mut h3: Option<HANDLE> = None;
    let mut h_event: HANDLE = null_mut();
    let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
    let mut buf3 = [0u8; 5];
    let mut rb3: u32 = 0;
    let mut read_pending = false;

    if let Some(c3) = col3_path {
        if let Some(handle3) = open_hid(c3, GENERIC_READ, true) {
            h_event = unsafe { CreateEventW(null(), 1, 0, null()) };
            if !h_event.is_null() {
                ov.hEvent = h_event;
                let ok = unsafe {
                    ReadFile(
                        handle3,
                        buf3.as_mut_ptr(),
                        buf3.len() as u32,
                        &mut rb3,
                        &mut ov,
                    )
                };
                if ok != 0 || unsafe { GetLastError() } == ERROR_IO_PENDING {
                    read_pending = true;
                }
            }
            h3 = Some(handle3);
        }
    }

    let Some(h4) = open_hid(col4_path, GENERIC_READ | GENERIC_WRITE, false) else {
        unsafe {
            if let Some(handle3) = h3 {
                if read_pending {
                    CancelIo(handle3);
                }
                if !h_event.is_null() {
                    CloseHandle(h_event);
                }
                CloseHandle(handle3);
            }
        }
        return (false, None);
    };

    let mut is_charging = false;
    let mut pct: Option<u8> = None;

    unsafe {
        let mut send_buf = [0u8; 64];
        send_buf[..6].copy_from_slice(&[0x0C, 0x0A, 0x01, 0xFE, 0x01, 0xFE]);

        if HidD_SetFeature(h4, send_buf.as_mut_ptr() as *mut _, 64) != 0 {
            if read_pending && !h_event.is_null() {
                if WaitForSingleObject(h_event, 400) == WAIT_OBJECT_0 {
                    if let Some(handle3) = h3 {
                        if GetOverlappedResult(handle3, &ov, &mut rb3, 0) != 0 && rb3 >= 5 {
                            let (chg, p) = parse_beken_packet(&buf3);
                            is_charging = chg;
                            pct = p;
                        }
                    }
                } else if let Some(handle3) = h3 {
                    CancelIo(handle3);
                }
            }
        }

        CloseHandle(h4);
        if let Some(handle3) = h3 {
            if !h_event.is_null() {
                CloseHandle(h_event);
            }
            CloseHandle(handle3);
        }
    }

    (is_charging, pct)
}

fn query_drivercore_hid(devices: &[&HidDevice]) -> (bool, Option<u8>) {
    for dev in devices {
        let Some(h) = open_hid(&dev.path, GENERIC_READ | GENERIC_WRITE, false)
            .or_else(|| open_hid(&dev.path, GENERIC_READ, false))
        else {
            continue;
        };
        for report_id in [0x00u8, 0x08, 0x04] {
            let mut buf = [0u8; 65];
            buf[0] = report_id;
            let ok = unsafe { HidD_GetFeature(h, buf.as_mut_ptr() as *mut _, 65) };
            if ok != 0 && (1..=100).contains(&buf[2]) && buf[3] <= 3 {
                unsafe { CloseHandle(h) };
                return (buf[3] != 0, Some(buf[2]));
            }
        }
        unsafe { CloseHandle(h) };
    }
    (false, None)
}

fn query_compx_hid(devices: &[&HidDevice]) -> (bool, Option<u8>) {
    for dev in devices {
        let Some(h) = open_hid(&dev.path, GENERIC_READ | GENERIC_WRITE, false) else {
            continue;
        };
        let mut req = [0u8; 17];
        req[0] = 0x08;
        req[1] = 0x04;
        let sum: u32 = req[..16].iter().map(|&b| b as u32).sum();
        req[16] = (0x55u32.wrapping_sub(sum) & 0xFF) as u8;

        let ok_set = unsafe { HidD_SetFeature(h, req.as_mut_ptr() as *mut _, 17) };
        if ok_set != 0 {
            thread::sleep(Duration::from_millis(30));
            let mut resp = [0u8; 17];
            resp[0] = 0x09;
            let ok_get = unsafe { HidD_GetFeature(h, resp.as_mut_ptr() as *mut _, 17) };
            if ok_get != 0 && resp[1] == 0x04 {
                let raw_lvl = resp[6];
                let pct = if (1..=10).contains(&raw_lvl) {
                    raw_lvl * 10
                } else {
                    raw_lvl.min(100)
                };
                if pct > 0 {
                    unsafe { CloseHandle(h) };
                    return (resp[7] != 0, Some(pct));
                }
            }
        }
        unsafe { CloseHandle(h) };
    }
    (false, None)
}

pub fn query_mouse_battery() -> BatteryInfo {
    let devices = find_attack_shark_devices();
    let Some(primary) = devices.first() else {
        return BatteryInfo {
            success: false,
            connected: false,
            model: "Attack Shark Mouse".to_string(),
            connection_type: None,
            percentage: None,
            charging: false,
            source: "disconnected".to_string(),
            status: "Disconnected".to_string(),
            detail: "No Attack Shark mouse/dongle detected.".to_string(),
        };
    };

    let model = primary.model.clone();
    let conn_type = primary.connection_type.clone();

    let (hid_charging, direct_pct) = match primary.family {
        Family::Beken => {
            let col4 = devices
                .iter()
                .find(|d| d.family == Family::Beken && d.sub_lower.contains("col04"));
            let col3 = devices
                .iter()
                .find(|d| d.family == Family::Beken && d.sub_lower.contains("col03"));
            if let Some(c4) = col4 {
                query_beken_hid(&c4.path, col3.map(|d| d.path.as_str()))
            } else if let Some(c3) = col3 {
                read_single_input_report(&c3.path, 5, 400)
                    .map(|pkt| parse_beken_packet(&pkt))
                    .unwrap_or((false, None))
            } else {
                (false, None)
            }
        }
        Family::DriverCore => {
            let dc: Vec<&HidDevice> = devices
                .iter()
                .filter(|d| d.family == Family::DriverCore)
                .collect();
            query_drivercore_hid(&dc)
        }
        Family::CompX => {
            let cx: Vec<&HidDevice> = devices
                .iter()
                .filter(|d| d.family == Family::CompX)
                .collect();
            query_compx_hid(&cx)
        }
        Family::Generic => (false, None),
    };

    let is_charging = conn_type == "Wired USB" || hid_charging;

    if let Some(pct) = direct_pct {
        return BatteryInfo {
            success: true,
            connected: true,
            model,
            connection_type: Some(conn_type),
            percentage: Some(pct),
            charging: is_charging,
            source: "direct_hid".to_string(),
            status: if is_charging {
                "Charging".to_string()
            } else {
                "On Battery".to_string()
            },
            detail: "Direct HID hardware reading".to_string(),
        };
    }

    BatteryInfo {
        success: true,
        connected: true,
        model,
        connection_type: Some(conn_type),
        percentage: None,
        charging: is_charging,
        source: "waiting_for_event".to_string(),
        status: if is_charging {
            "Charging".to_string()
        } else {
            "Connected".to_string()
        },
        detail: "Connected — wake mouse to read battery.".to_string(),
    }
}
