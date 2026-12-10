use crate::battery::{
    event_to_info, find_event_device, listen_battery_events, query_mouse_battery, BatteryInfo,
};
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::ffi::OsStr;
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateBitmap, CreateCompatibleBitmap, CreateCompatibleDC,
    CreateDIBSection, DeleteDC, DeleteObject, EndPaint, GetDC, GetDeviceCaps, InvalidateRect,
    ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP,
    LOGPIXELSY, PAINTSTRUCT, SRCCOPY,
};
use windows_sys::Win32::Graphics::GdiPlus::{
    FillModeAlternate, FontStyleBold, FontStyleRegular, GdipAddPathArc, GdipClosePathFigure,
    GdipCreateFont, GdipCreateFontFamilyFromName, GdipCreateFromHDC, GdipCreatePath,
    GdipCreatePen1, GdipCreateSolidFill, GdipCreateStringFormat, GdipDeleteBrush, GdipDeleteFont,
    GdipDeleteFontFamily, GdipDeleteGraphics, GdipDeletePath, GdipDeletePen,
    GdipDeleteStringFormat, GdipDrawArc, GdipDrawPath, GdipDrawString, GdipFillEllipse,
    GdipFillPath, GdipSetPenEndCap, GdipSetPenStartCap, GdipSetSmoothingMode,
    GdipSetStringFormatAlign, GdipSetStringFormatLineAlign, GdipSetTextRenderingHint,
    GdiplusShutdown, GdiplusStartup, GdiplusStartupInput, GpBrush, GpFont, GpFontFamily,
    GpGraphics, GpPath, GpPen, GpStringFormat, LineCapRound, SmoothingModeAntiAlias,
    StringAlignmentCenter, StringAlignmentNear, TextRenderingHintClearTypeGridFit, UnitPixel,
};
use windows_sys::Win32::System::Diagnostics::Debug::MessageBeep;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW,
    DefWindowProcW, DestroyIcon, DestroyMenu, DispatchMessageW, GetClientRect, GetCursorPos,
    GetMessageW, KillTimer, LoadCursorW, LoadImageW, MessageBoxW, PostMessageW, PostQuitMessage,
    RegisterClassExW, SendMessageW, SetCursor, SetForegroundWindow, SetTimer, SetWindowPos,
    ShowWindow, TrackPopupMenu, TranslateMessage, CS_HREDRAW, CS_VREDRAW, HICON, ICONINFO,
    ICON_BIG, ICON_SMALL, IDC_ARROW, IDC_HAND, IDNO, IDYES, IMAGE_ICON, LR_DEFAULTSIZE,
    LR_LOADFROMFILE, MB_ICONEXCLAMATION, MB_ICONQUESTION, MB_YESNOCANCEL, MF_SEPARATOR,
    MF_STRING, MSG, SC_MINIMIZE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SW_HIDE, SW_RESTORE,
    SW_SHOW, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD, WM_APP, WM_CLOSE, WM_CREATE,
    WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR, WM_SETICON, WM_SYSCOMMAND, WM_TIMER,
    WNDCLASSEXW, WS_CAPTION, WS_EX_APPWINDOW, WS_MINIMIZEBOX, WS_SYSMENU,
};

const WM_BATTERY_RESULT: u32 = WM_APP + 1;
const WM_TRAYICON: u32 = WM_APP + 2;
const WM_BATTERY_EVENT: u32 = WM_APP + 3;
const WM_MOUSELEAVE: u32 = 0x02A3;
const TIMER_AUTO_ID: usize = 1;
const TRAY_ICON_ID: u32 = 1001;
const MENU_SHOW: usize = 2001;
const MENU_REFRESH: usize = 2002;
const MENU_QUIT: usize = 2003;

static GOOD_BOY_WAV: &[u8] = include_bytes!("good_boy.wav");

#[link(name = "winmm")]
extern "system" {
    fn PlaySoundW(pszSound: *const u8, hmod: *mut std::ffi::c_void, fdwSound: u32) -> i32;
}

const NORMAL_W: i32 = 404;
const NORMAL_H: i32 = 540;
const MINI_W: i32 = 260;
const MINI_H: i32 = 94;

const INTERVALS: [(&str, u32); 3] = [("Off", 0), ("1m", 60_000), ("5m", 300_000)];

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum ThemeMode {
    Light,
    Dark,
}

#[derive(Default, Serialize, Deserialize)]
struct CachedState {
    theme: Option<ThemeMode>,
    timestamp: Option<String>,
    percentage: Option<u8>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ButtonId {
    Theme,
    Mini,
    Expand,
    Refresh,
    Auto,
    Alert,
}

#[derive(Clone, Copy)]
struct HitRect {
    id: ButtonId,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl HitRect {
    fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

struct Palette {
    bg_app: u32,
    bg_card: u32,
    bg_card_alt: u32,
    border_card: u32,
    border_subtle: u32,
    btn_hover: u32,
    text_primary: u32,
    text_secondary: u32,
    text_muted: u32,
    accent_orange: u32,
    accent_orange_hover: u32,
    accent_blue: u32,
    accent_blue_hover: u32,
    green: u32,
    amber: u32,
    red: u32,
    cyan: u32,
    track: u32,
    badge_ok: (u32, u32, u32),
    badge_chg: (u32, u32, u32),
    badge_wait: (u32, u32, u32),
    badge_disc: (u32, u32, u32),
}

const fn argb(r: u8, g: u8, b: u8) -> u32 {
    0xFF00_0000 | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

fn palette(mode: ThemeMode) -> Palette {
    match mode {
        ThemeMode::Light => Palette {
            bg_app: argb(0xF1, 0xF5, 0xF9),
            bg_card: argb(0xFF, 0xFF, 0xFF),
            bg_card_alt: argb(0xF8, 0xFA, 0xFC),
            border_card: argb(0xE2, 0xE8, 0xF0),
            border_subtle: argb(0xCB, 0xD5, 0xE1),
            btn_hover: argb(0xE2, 0xE8, 0xF0),
            text_primary: argb(0x0F, 0x17, 0x2A),
            text_secondary: argb(0x47, 0x55, 0x69),
            text_muted: argb(0x94, 0xA3, 0xB8),
            accent_orange: argb(0xFF, 0x6B, 0x2B),
            accent_orange_hover: argb(0xEA, 0x58, 0x0C),
            accent_blue: argb(0x25, 0x63, 0xEB),
            accent_blue_hover: argb(0x1D, 0x4E, 0xD8),
            green: argb(0x10, 0xB9, 0x81),
            amber: argb(0xF5, 0x9E, 0x0B),
            red: argb(0xEF, 0x44, 0x44),
            cyan: argb(0x0E, 0xA5, 0xE9),
            track: argb(0xE2, 0xE8, 0xF0),
            badge_ok: (
                argb(0xEC, 0xFD, 0xF5),
                argb(0x05, 0x96, 0x69),
                argb(0x10, 0xB9, 0x81),
            ),
            badge_chg: (
                argb(0xF0, 0xF9, 0xFF),
                argb(0x02, 0x84, 0xC7),
                argb(0x0E, 0xA5, 0xE9),
            ),
            badge_wait: (
                argb(0xFF, 0xFB, 0xEB),
                argb(0xD9, 0x77, 0x06),
                argb(0xF5, 0x9E, 0x0B),
            ),
            badge_disc: (
                argb(0xFE, 0xF2, 0xF2),
                argb(0xDC, 0x26, 0x26),
                argb(0xEF, 0x44, 0x44),
            ),
        },
        ThemeMode::Dark => Palette {
            bg_app: argb(0x0B, 0x0F, 0x17),
            bg_card: argb(0x13, 0x1A, 0x26),
            bg_card_alt: argb(0x1A, 0x22, 0x32),
            border_card: argb(0x1F, 0x29, 0x37),
            border_subtle: argb(0x2B, 0x35, 0x44),
            btn_hover: argb(0x26, 0x31, 0x45),
            text_primary: argb(0xF8, 0xFA, 0xFC),
            text_secondary: argb(0x94, 0xA3, 0xB8),
            text_muted: argb(0x64, 0x74, 0x8B),
            accent_orange: argb(0xF9, 0x73, 0x16),
            accent_orange_hover: argb(0xFB, 0x92, 0x3C),
            accent_blue: argb(0x3B, 0x82, 0xF6),
            accent_blue_hover: argb(0x60, 0xA5, 0xFA),
            green: argb(0x10, 0xB9, 0x81),
            amber: argb(0xF5, 0x9E, 0x0B),
            red: argb(0xEF, 0x44, 0x44),
            cyan: argb(0x06, 0xB6, 0xD4),
            track: argb(0x1E, 0x29, 0x3B),
            badge_ok: (
                argb(0x0F, 0x29, 0x22),
                argb(0x10, 0xB9, 0x81),
                argb(0x10, 0xB9, 0x81),
            ),
            badge_chg: (
                argb(0x0F, 0x29, 0x33),
                argb(0x06, 0xB6, 0xD4),
                argb(0x06, 0xB6, 0xD4),
            ),
            badge_wait: (
                argb(0x29, 0x22, 0x11),
                argb(0xF5, 0x9E, 0x0B),
                argb(0xF5, 0x9E, 0x0B),
            ),
            badge_disc: (
                argb(0x2A, 0x15, 0x19),
                argb(0xEF, 0x44, 0x44),
                argb(0xEF, 0x44, 0x44),
            ),
        },
    }
}

struct AppState {
    hwnd: HWND,
    scale: f32,
    theme: ThemeMode,
    mini_mode: bool,
    low_alert_enabled: bool,
    low_alert_triggered: bool,
    interval_idx: usize,
    is_fetching: bool,
    last_updated_str: String,
    rx: Option<Receiver<BatteryInfo>>,
    /// Battery reports the mouse sends on its own (background listener).
    ev_rx: Option<Receiver<BatteryInfo>>,
    /// Latest mouse-sent reading this session; overrides the query estimate.
    event_info: Option<BatteryInfo>,
    event_time: Option<String>,
    last_info: Option<BatteryInfo>,
    history: Vec<(String, u8)>,
    cache_path: PathBuf,
    hovered_btn: Option<ButtonId>,
    tracking_mouse: bool,
    hit_rects: Vec<HitRect>,
    tray_icon: HICON,
}

thread_local! {
    static STATE: RefCell<Option<AppState>> = const { RefCell::new(None) };
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

impl AppState {
    fn new(hwnd: HWND, scale: f32) -> Self {
        let local_app = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".to_string());
        let cache_path = PathBuf::from(local_app)
            .join("MouseBatteryMonitor")
            .join("last_state.json");

        let mut theme = ThemeMode::Light;
        let mut history = Vec::new();
        if let Ok(raw) = fs::read_to_string(&cache_path) {
            if let Ok(cached) = serde_json::from_str::<CachedState>(&raw) {
                if let Some(t) = cached.theme {
                    theme = t;
                }
                if let (Some(ts), Some(pct)) = (cached.timestamp, cached.percentage) {
                    if pct <= 100 {
                        history.push((ts, pct));
                    }
                }
            }
        }

        Self {
            hwnd,
            scale,
            theme,
            mini_mode: false,
            low_alert_enabled: true,
            low_alert_triggered: false,
            interval_idx: 0,
            is_fetching: false,
            last_updated_str: "--:--:--".to_string(),
            rx: None,
            ev_rx: None,
            event_info: None,
            event_time: None,
            last_info: None,
            history,
            cache_path,
            hovered_btn: None,
            tracking_mouse: false,
            hit_rects: Vec::new(),
            tray_icon: null_mut(),
        }
    }

    fn save_state(&self, ts: Option<&str>, pct: Option<u8>) {
        let mut state = fs::read_to_string(&self.cache_path)
            .ok()
            .and_then(|s| serde_json::from_str::<CachedState>(&s).ok())
            .unwrap_or_default();
        state.theme = Some(self.theme);
        if let (Some(t), Some(p)) = (ts, pct) {
            state.timestamp = Some(t.to_string());
            state.percentage = Some(p);
        }
        if let Some(parent) = self.cache_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string(&state) {
            let _ = fs::write(&self.cache_path, json);
        }
    }

    fn trigger_refresh(&mut self) {
        if self.is_fetching {
            return;
        }
        self.is_fetching = true;
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let hwnd_val = self.hwnd as usize;
        thread::spawn(move || {
            let info = query_mouse_battery();
            let _ = tx.send(info);
            unsafe {
                PostMessageW(hwnd_val as HWND, WM_BATTERY_RESULT, 0, 0);
            }
        });
        self.invalidate();
    }

    fn handle_result(&mut self) {
        let Some(rx) = &self.rx else {
            return;
        };
        if let Ok(info) = rx.try_recv() {
            self.is_fetching = false;
            self.rx = None;
            let now = Local::now().format("%H:%M:%S").to_string();
            self.last_updated_str = now.clone();

            match &self.event_info {
                // The mouse already reported its battery this session: the query's
                // 10%-step value is stale, so only use it to notice a disconnect.
                Some(ev) if info.connected => self.last_info = Some(ev.clone()),
                _ => {
                    self.apply_reading(&info, &now, false);
                    self.last_info = Some(info);
                }
            }
            self.update_tray();
            self.invalidate();
        }
    }

    /// Low-battery alert + history for a reading. Only mouse-sent events are saved
    /// to last_state.json; query results are estimates.
    fn apply_reading(&mut self, info: &BatteryInfo, now: &str, save: bool) {
        if !info.connected {
            return;
        }
        let Some(pct) = info.percentage else {
            return;
        };
        if info.charging {
            self.low_alert_triggered = false;
        } else if pct <= 20 {
            if self.low_alert_enabled && !self.low_alert_triggered {
                self.low_alert_triggered = true;
                unsafe {
                    MessageBeep(MB_ICONEXCLAMATION);
                }
            }
        } else {
            self.low_alert_triggered = false;
        }

        if self.history.last().map(|(_, p)| *p) != Some(pct) {
            self.history.push((now.to_string(), pct));
            if self.history.len() > 20 {
                self.history.remove(0);
            }
        }
        if save {
            let stamp = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
            self.save_state(Some(&stamp), Some(pct));
        }
    }

    fn start_event_listener(&mut self) {
        let (tx, rx) = mpsc::channel();
        self.ev_rx = Some(rx);
        let hwnd_val = self.hwnd as usize;
        thread::spawn(move || event_listener_loop(tx, hwnd_val));
    }

    fn handle_event(&mut self) {
        let Some(rx) = &self.ev_rx else {
            return;
        };
        let Some(info) = rx.try_iter().last() else {
            return;
        };
        let now = Local::now().format("%H:%M:%S").to_string();
        self.last_updated_str = now.clone();
        self.event_time = Some(now.clone());
        self.apply_reading(&info, &now, true);
        self.event_info = Some(info.clone());
        self.last_info = Some(info);
        self.update_tray();
        self.invalidate();
    }

    /// Text describing where the shown % came from.
    fn source_label(&self, info: &BatteryInfo) -> String {
        if info.source == "event" {
            match &self.event_time {
                Some(t) => format!("Reported by mouse at {t}"),
                None => "Reported by mouse".to_string(),
            }
        } else {
            "Estimate (10% steps) — waiting for mouse report".to_string()
        }
    }

    fn update_tray(&mut self) {
        let (connected, pct, charging, tip) = match &self.last_info {
            None => (
                false,
                None,
                false,
                "Attack Shark Battery Monitor (Checking...)".to_string(),
            ),
            Some(info) if !info.connected => (
                false,
                None,
                false,
                "Attack Shark Mouse: Disconnected".to_string(),
            ),
            Some(info) => {
                let conn = info.connection_type.as_deref().unwrap_or("2.4G Wireless");
                let state_txt = if info.charging { "Charging" } else { "On Battery" };
                match info.percentage {
                    Some(v) => (
                        true,
                        Some(v),
                        info.charging,
                        format!(
                            "{}: {}{}% ({}, {})",
                            info.model,
                            if info.source == "event" { "" } else { "~" },
                            v,
                            state_txt,
                            conn
                        ),
                    ),
                    None => {
                        let cached = if info.source == "waiting_for_event" {
                            self.history.last().map(|(_, p)| *p)
                        } else {
                            None
                        };
                        let label = cached
                            .map(|v| format!("~{}%", v))
                            .unwrap_or_else(|| "Connected".to_string());
                        (
                            true,
                            cached,
                            info.charging,
                            format!("{}: {} ({})", info.model, label, conn),
                        )
                    }
                }
            }
        };

        let new_icon = unsafe { create_tray_icon(pct, charging, connected) };
        let is_add = self.tray_icon.is_null();
        if !self.tray_icon.is_null() {
            unsafe { DestroyIcon(self.tray_icon) };
        }
        self.tray_icon = new_icon;

        let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = self.hwnd;
        nid.uID = TRAY_ICON_ID;
        nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        nid.uCallbackMessage = WM_TRAYICON;
        nid.hIcon = self.tray_icon;

        let wtip: Vec<u16> = OsStr::new(&tip).encode_wide().collect();
        let copy_len = wtip.len().min(nid.szTip.len() - 1);
        nid.szTip[..copy_len].copy_from_slice(&wtip[..copy_len]);

        unsafe {
            Shell_NotifyIconW(if is_add { NIM_ADD } else { NIM_MODIFY }, &nid);
        }
    }

    fn remove_tray(&mut self) {
        let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = self.hwnd;
        nid.uID = TRAY_ICON_ID;
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &nid);
            if !self.tray_icon.is_null() {
                DestroyIcon(self.tray_icon);
                self.tray_icon = null_mut();
            }
        }
    }

    fn toggle_theme(&mut self) {
        self.theme = match self.theme {
            ThemeMode::Light => ThemeMode::Dark,
            ThemeMode::Dark => ThemeMode::Light,
        };
        self.save_state(None, None);
        apply_titlebar_theme(self.hwnd, self.theme == ThemeMode::Dark);
        self.invalidate();
    }

    fn toggle_mini(&mut self) {
        self.mini_mode = !self.mini_mode;
        self.hovered_btn = None;
        let (lw, lh) = if self.mini_mode {
            (MINI_W, MINI_H)
        } else {
            (NORMAL_W, NORMAL_H)
        };
        let (ww, wh) = calc_window_size((lw as f32 * self.scale) as i32, (lh as f32 * self.scale) as i32);
        unsafe {
            SetWindowPos(
                self.hwnd,
                null_mut(),
                0,
                0,
                ww,
                wh,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        self.invalidate();
    }

    fn cycle_interval(&mut self) {
        self.interval_idx = (self.interval_idx + 1) % INTERVALS.len();
        let ms = INTERVALS[self.interval_idx].1;
        unsafe {
            KillTimer(self.hwnd, TIMER_AUTO_ID);
            if ms > 0 {
                SetTimer(self.hwnd, TIMER_AUTO_ID, ms, None);
            }
        }
        self.invalidate();
    }

    fn invalidate(&self) {
        unsafe {
            InvalidateRect(self.hwnd, null(), 0);
        }
    }

    fn color_for_pct(&self, p: &Palette, pct: Option<u8>, charging: bool) -> u32 {
        if charging {
            return p.cyan;
        }
        match pct {
            None => p.text_muted,
            Some(v) if v > 45 => p.green,
            Some(v) if v > 20 => p.amber,
            Some(_) => p.red,
        }
    }

    fn build_hit_rects(&mut self) {
        self.hit_rects.clear();
        if self.mini_mode {
            self.hit_rects.push(HitRect {
                id: ButtonId::Expand,
                x: 186.0,
                y: 20.0,
                w: 54.0,
                h: 24.0,
            });
        } else {
            self.hit_rects.push(HitRect {
                id: ButtonId::Theme,
                x: 264.0,
                y: 16.0,
                w: 58.0,
                h: 26.0,
            });
            self.hit_rects.push(HitRect {
                id: ButtonId::Mini,
                x: 328.0,
                y: 16.0,
                w: 56.0,
                h: 26.0,
            });
            self.hit_rects.push(HitRect {
                id: ButtonId::Refresh,
                x: 20.0,
                y: 486.0,
                w: 132.0,
                h: 36.0,
            });
            self.hit_rects.push(HitRect {
                id: ButtonId::Auto,
                x: 162.0,
                y: 486.0,
                w: 106.0,
                h: 36.0,
            });
            self.hit_rects.push(HitRect {
                id: ButtonId::Alert,
                x: 278.0,
                y: 486.0,
                w: 106.0,
                h: 36.0,
            });
        }
    }
}

/// Background thread: listen for the mouse's battery events forever, reconnecting
/// with backoff (2s -> 30s) when the dongle/mouse is missing or unplugged.
fn event_listener_loop(tx: Sender<BatteryInfo>, hwnd_val: usize) {
    let mut backoff = Duration::from_secs(2);
    loop {
        if let Some(dev) = find_event_device() {
            let started = Instant::now();
            let mut window_gone = false;
            let _ = listen_battery_events(&dev, None, |ev, _| {
                if tx.send(event_to_info(&dev, &ev)).is_err() {
                    window_gone = true;
                    return false;
                }
                unsafe {
                    PostMessageW(hwnd_val as HWND, WM_BATTERY_EVENT, 0, 0);
                }
                true
            });
            if window_gone {
                return;
            }
            // A connection that held for a while was healthy: retry quickly.
            if started.elapsed() > Duration::from_secs(30) {
                backoff = Duration::from_secs(2);
            }
        }
        thread::sleep(backoff);
        backoff = (backoff * 2).min(Duration::from_secs(30));
    }
}

fn apply_titlebar_theme(hwnd: HWND, dark: bool) {
    let val: i32 = if dark { 1 } else { 0 };
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            20, // DWMWA_USE_IMMERSIVE_DARK_MODE
            &val as *const i32 as *const _,
            std::mem::size_of::<i32>() as u32,
        );
    }
}

fn calc_window_size(client_w: i32, client_h: i32) -> (i32, i32) {
    let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: client_w,
        bottom: client_h,
    };
    unsafe {
        AdjustWindowRectEx(&mut rc, style, 0, WS_EX_APPWINDOW);
    }
    (rc.right - rc.left, rc.bottom - rc.top)
}

unsafe fn make_round_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> *mut GpPath {
    let mut path: *mut GpPath = null_mut();
    GdipCreatePath(FillModeAlternate, &mut path);
    let d = (r * 2.0).min(w).min(h);
    GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
    GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
    GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
    GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
    GdipClosePathFigure(path);
    path
}

unsafe fn draw_round_box(
    g: *mut GpGraphics,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    fill: u32,
    border: Option<(u32, f32)>,
) {
    let path = make_round_path(x, y, w, h, r);
    let mut brush: *mut GpBrush = null_mut();
    GdipCreateSolidFill(fill, &mut brush as *mut *mut GpBrush as *mut _);
    GdipFillPath(g, brush, path);
    GdipDeleteBrush(brush);

    if let Some((bd_col, bd_w)) = border {
        let mut pen: *mut GpPen = null_mut();
        GdipCreatePen1(bd_col, bd_w, UnitPixel, &mut pen);
        GdipDrawPath(g, pen, path);
        GdipDeletePen(pen);
    }
    GdipDeletePath(path);
}

unsafe fn draw_text(
    g: *mut GpGraphics,
    family: *mut GpFontFamily,
    text: &str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    size_px: f32,
    bold: bool,
    color: u32,
    center: bool,
) {
    let style = if bold { FontStyleBold } else { FontStyleRegular };
    let mut font: *mut GpFont = null_mut();
    GdipCreateFont(family, size_px, style, UnitPixel, &mut font);

    let mut fmt: *mut GpStringFormat = null_mut();
    GdipCreateStringFormat(0, 0, &mut fmt);
    GdipSetStringFormatAlign(
        fmt,
        if center {
            StringAlignmentCenter
        } else {
            StringAlignmentNear
        },
    );
    GdipSetStringFormatLineAlign(fmt, StringAlignmentCenter);

    let mut brush: *mut GpBrush = null_mut();
    GdipCreateSolidFill(color, &mut brush as *mut *mut GpBrush as *mut _);

    let wtext: Vec<u16> = OsStr::new(text).encode_wide().collect();
    let rect = windows_sys::Win32::Graphics::GdiPlus::RectF {
        X: x,
        Y: y,
        Width: w,
        Height: h,
    };
    GdipDrawString(g, wtext.as_ptr(), wtext.len() as i32, font, &rect, fmt, brush);

    GdipDeleteBrush(brush);
    GdipDeleteStringFormat(fmt);
    GdipDeleteFont(font);
}

unsafe fn draw_pill_btn(
    g: *mut GpGraphics,
    family: *mut GpFontFamily,
    hr: &HitRect,
    s: f32,
    label: &str,
    bg: u32,
    fg: u32,
    bd: u32,
    font_px: f32,
) {
    draw_round_box(
        g,
        hr.x * s,
        hr.y * s,
        hr.w * s,
        hr.h * s,
        10.0 * s,
        bg,
        Some((bd, 1.0 * s)),
    );
    draw_text(
        g,
        family,
        label,
        hr.x * s,
        hr.y * s,
        hr.w * s,
        hr.h * s,
        font_px * s,
        true,
        fg,
        true,
    );
}

unsafe fn paint_window(state: &mut AppState) {
    state.build_hit_rects();
    let p = palette(state.theme);
    let s = state.scale;

    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let hdc = BeginPaint(state.hwnd, &mut ps);

    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(state.hwnd, &mut rc);
    let cw = (rc.right - rc.left).max(1);
    let ch = (rc.bottom - rc.top).max(1);

    let mem_dc = CreateCompatibleDC(hdc);
    let bmp = CreateCompatibleBitmap(hdc, cw, ch);
    let old_bmp = SelectObject(mem_dc, bmp);

    let mut g: *mut GpGraphics = null_mut();
    GdipCreateFromHDC(mem_dc, &mut g);
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetTextRenderingHint(g, TextRenderingHintClearTypeGridFit);

    // Clear background
    let mut bg_brush: *mut GpBrush = null_mut();
    GdipCreateSolidFill(p.bg_app, &mut bg_brush as *mut *mut GpBrush as *mut _);
    windows_sys::Win32::Graphics::GdiPlus::GdipFillRectangle(
        g,
        bg_brush,
        0.0,
        0.0,
        cw as f32,
        ch as f32,
    );
    GdipDeleteBrush(bg_brush);

    let mut family: *mut GpFontFamily = null_mut();
    let fname = to_wide("Segoe UI");
    GdipCreateFontFamilyFromName(fname.as_ptr(), null_mut(), &mut family);

    if state.mini_mode {
        draw_round_box(
            g,
            8.0 * s,
            8.0 * s,
            244.0 * s,
            78.0 * s,
            14.0 * s,
            p.bg_card,
            Some((p.border_card, 1.0 * s)),
        );

        let (pct, charging, status_str) = match &state.last_info {
            None => (None, false, "Checking...".to_string()),
            Some(info) if !info.connected => (None, false, "Disconnected".to_string()),
            Some(info) => {
                let conn = info
                    .connection_type
                    .clone()
                    .unwrap_or_else(|| "2.4G".to_string());
                if info.percentage.is_none() {
                    if info.source == "waiting_for_event" {
                        if let Some((_, last_p)) = state.history.last() {
                            (Some(*last_p), info.charging, "Last known".to_string())
                        } else {
                            (None, info.charging, "Waiting...".to_string())
                        }
                    } else {
                        (None, info.charging, "Sync...".to_string())
                    }
                } else if info.source != "event" {
                    (info.percentage, info.charging, "Estimate".to_string())
                } else if info.charging {
                    (info.percentage, true, "Charging".to_string())
                } else {
                    (info.percentage, false, conn)
                }
            }
        };

        let col = state.color_for_pct(&p, pct, charging);
        let pct_str = pct.map(|v| format!("{v}%")).unwrap_or_else(|| "--%".into());
        draw_text(
            g,
            family,
            &pct_str,
            20.0 * s,
            16.0 * s,
            72.0 * s,
            32.0 * s,
            22.0 * s,
            true,
            col,
            false,
        );
        draw_text(
            g,
            family,
            &status_str,
            92.0 * s,
            18.0 * s,
            90.0 * s,
            28.0 * s,
            12.0 * s,
            false,
            p.text_secondary,
            false,
        );

        let exp_hr = state.hit_rects[0];
        let exp_bg = if state.hovered_btn == Some(ButtonId::Expand) {
            p.btn_hover
        } else {
            p.bg_card_alt
        };
        draw_pill_btn(
            g,
            family,
            &exp_hr,
            s,
            "Expand",
            exp_bg,
            p.text_primary,
            p.border_subtle,
            11.0,
        );

        draw_round_box(
            g,
            20.0 * s,
            60.0 * s,
            220.0 * s,
            9.0 * s,
            4.5 * s,
            p.track,
            None,
        );
        if let Some(v) = pct {
            if v > 0 {
                let fw = (220.0 * (v as f32 / 100.0)).max(9.0);
                draw_round_box(g, 20.0 * s, 60.0 * s, fw * s, 9.0 * s, 4.5 * s, col, None);
            }
        }
    } else {
        // --- Header ---
        draw_text(
            g,
            family,
            "ATTACK SHARK",
            20.0 * s,
            16.0 * s,
            160.0 * s,
            20.0 * s,
            11.5 * s,
            true,
            p.accent_orange,
            false,
        );

        let model_title = match &state.last_info {
            Some(info) => {
                if info.model == "Attack Shark Mouse" {
                    "Universal Wireless Mouse".to_string()
                } else if info.model.to_lowercase().starts_with("attack shark ") {
                    info.model[13..].to_string()
                } else {
                    info.model.clone()
                }
            }
            None => "Universal Wireless Mouse".to_string(),
        };
        draw_text(
            g,
            family,
            &model_title,
            20.0 * s,
            38.0 * s,
            300.0 * s,
            30.0 * s,
            21.0 * s,
            true,
            p.text_primary,
            false,
        );

        let theme_label = if state.theme == ThemeMode::Light {
            "Dark"
        } else {
            "Light"
        };
        for hr in &state.hit_rects {
            match hr.id {
                ButtonId::Theme => {
                    let bg = if state.hovered_btn == Some(ButtonId::Theme) {
                        p.btn_hover
                    } else {
                        p.bg_card
                    };
                    draw_pill_btn(g, family, hr, s, theme_label, bg, p.text_secondary, p.border_subtle, 11.5);
                }
                ButtonId::Mini => {
                    let bg = if state.hovered_btn == Some(ButtonId::Mini) {
                        p.btn_hover
                    } else {
                        p.bg_card
                    };
                    draw_pill_btn(g, family, hr, s, "Mini", bg, p.text_secondary, p.border_subtle, 11.5);
                }
                _ => {}
            }
        }

        // --- State extraction ---
        let (pct, charging, badge_text, subtext, badge_cols, conn_val, conn_sub) =
            match &state.last_info {
                None => (
                    None,
                    false,
                    "CHECKING".to_string(),
                    "Reading device...".to_string(),
                    p.badge_wait,
                    "--".to_string(),
                    "Scanning HID...".to_string(),
                ),
                Some(info) if !info.connected => (
                    None,
                    false,
                    "DISCONNECTED".to_string(),
                    info.detail.clone(),
                    p.badge_disc,
                    "Offline".to_string(),
                    "No dongle found".to_string(),
                ),
                Some(info) => {
                    let conn = info
                        .connection_type
                        .clone()
                        .unwrap_or_else(|| "2.4G Wireless".to_string());
                    let conn_upper = conn.to_uppercase();
                    match info.percentage {
                        None => {
                            let b_txt = if info.charging {
                                format!("CHARGING ({conn_upper})")
                            } else if info.source == "waiting_for_event" {
                                "WAITING FOR SYNC".to_string()
                            } else {
                                conn_upper
                            };
                            let b_col = if info.charging {
                                p.badge_chg
                            } else {
                                p.badge_wait
                            };
                            if info.source == "waiting_for_event" {
                                if let Some((_, last_p)) = state.history.last() {
                                    (
                                        Some(*last_p),
                                        info.charging,
                                        b_txt,
                                        "Cached reading — wake mouse to refresh".to_string(),
                                        b_col,
                                        conn,
                                        "Cached state".to_string(),
                                    )
                                } else {
                                    (
                                        None,
                                        info.charging,
                                        b_txt,
                                        info.detail.clone(),
                                        b_col,
                                        conn,
                                        "Waiting for HID".to_string(),
                                    )
                                }
                            } else {
                                (
                                    None,
                                    info.charging,
                                    b_txt,
                                    info.detail.clone(),
                                    b_col,
                                    conn,
                                    "Waiting for HID".to_string(),
                                )
                            }
                        }
                        Some(v) => {
                            if info.charging {
                                (
                                    Some(v),
                                    true,
                                    format!("CHARGING ({conn_upper})"),
                                    state.source_label(info),
                                    p.badge_chg,
                                    conn,
                                    (if info.source == "event" { "Mouse report" } else { "Estimate" }).to_string(),
                                )
                            } else {
                                (
                                    Some(v),
                                    false,
                                    conn_upper,
                                    state.source_label(info),
                                    p.badge_ok,
                                    conn,
                                    (if info.source == "event" { "Mouse report" } else { "Estimate" }).to_string(),
                                )
                            }
                        }
                    }
                }
            };

        // --- Hero Gauge Card ---
        draw_round_box(
            g,
            20.0 * s,
            84.0 * s,
            364.0 * s,
            286.0 * s,
            16.0 * s,
            p.bg_card,
            Some((p.border_card, 1.0 * s)),
        );

        let (b_bg, b_fg, b_dot) = badge_cols;
        let pill_w = ((badge_text.len() as f32) * 7.8 + 38.0).max(128.0);
        let px = 202.0 - pill_w * 0.5;
        draw_round_box(g, px * s, 102.0 * s, pill_w * s, 26.0 * s, 13.0 * s, b_bg, None);

        let mut dot_brush: *mut GpBrush = null_mut();
        GdipCreateSolidFill(b_dot, &mut dot_brush as *mut *mut GpBrush as *mut _);
        GdipFillEllipse(g, dot_brush, (px + 12.0) * s, 111.5 * s, 7.0 * s, 7.0 * s);
        GdipDeleteBrush(dot_brush);

        draw_text(
            g,
            family,
            &badge_text,
            (px + 20.0) * s,
            102.0 * s,
            (pill_w - 26.0) * s,
            26.0 * s,
            11.0 * s,
            true,
            b_fg,
            true,
        );

        // 270-degree Circular Arc Gauge
        let cx = 202.0 * s;
        let cy = 228.0 * s;
        let r = 72.0 * s;
        let mut track_pen: *mut GpPen = null_mut();
        GdipCreatePen1(p.track, 13.0 * s, UnitPixel, &mut track_pen);
        GdipSetPenStartCap(track_pen, LineCapRound);
        GdipSetPenEndCap(track_pen, LineCapRound);
        GdipDrawArc(g, track_pen, cx - r, cy - r, r * 2.0, r * 2.0, 135.0, 270.0);
        GdipDeletePen(track_pen);

        let gauge_col = state.color_for_pct(&p, pct, charging);
        if let Some(v) = pct {
            if v > 0 {
                let sweep = 270.0 * (v.min(100) as f32 / 100.0);
                let mut val_pen: *mut GpPen = null_mut();
                GdipCreatePen1(gauge_col, 13.0 * s, UnitPixel, &mut val_pen);
                GdipSetPenStartCap(val_pen, LineCapRound);
                GdipSetPenEndCap(val_pen, LineCapRound);
                GdipDrawArc(g, val_pen, cx - r, cy - r, r * 2.0, r * 2.0, 135.0, sweep);
                GdipDeletePen(val_pen);
            }
        }

        let pct_str = pct.map(|v| format!("{v}%")).unwrap_or_else(|| "--%".into());
        draw_text(
            g,
            family,
            &pct_str,
            100.0 * s,
            192.0 * s,
            204.0 * s,
            48.0 * s,
            40.0 * s,
            true,
            if pct.is_some() { gauge_col } else { p.text_muted },
            true,
        );

        let inner_sub = if charging {
            "Charging"
        } else if pct.is_some() {
            "On Battery"
        } else {
            ""
        };
        draw_text(
            g,
            family,
            inner_sub,
            100.0 * s,
            242.0 * s,
            204.0 * s,
            20.0 * s,
            12.5 * s,
            false,
            p.text_secondary,
            true,
        );

        draw_text(
            g,
            family,
            &subtext,
            32.0 * s,
            334.0 * s,
            340.0 * s,
            22.0 * s,
            12.5 * s,
            false,
            p.text_secondary,
            true,
        );

        // --- Two-Column Metric Cards ---
        let session_val = if state.history.len() >= 2 {
            let (_t0, p0) = &state.history[0];
            let (_, p1) = &state.history[state.history.len() - 1];
            let delta = *p1 as i16 - *p0 as i16;
            let sign = if delta > 0 { "+" } else { "" };
            format!("{p0}% -> {p1}% ({sign}{delta}%)")
        } else if let Some((t0, p0)) = state.history.first() {
            format!("Start {p0}% ({t0})")
        } else {
            "--".to_string()
        };
        let session_sub = format!("Updated {}", state.last_updated_str);

        for (idx, (title, val, sub)) in [
            ("CONNECTION", conn_val.as_str(), conn_sub.as_str()),
            ("SESSION", session_val.as_str(), session_sub.as_str()),
        ]
        .into_iter()
        .enumerate()
        {
            let card_x = if idx == 0 { 20.0 } else { 208.0 };
            draw_round_box(
                g,
                card_x * s,
                384.0 * s,
                176.0 * s,
                84.0 * s,
                14.0 * s,
                p.bg_card,
                Some((p.border_card, 1.0 * s)),
            );
            draw_text(
                g,
                family,
                title,
                (card_x + 14.0) * s,
                396.0 * s,
                148.0 * s,
                16.0 * s,
                10.5 * s,
                true,
                p.text_muted,
                false,
            );
            draw_text(
                g,
                family,
                val,
                (card_x + 14.0) * s,
                416.0 * s,
                148.0 * s,
                22.0 * s,
                13.5 * s,
                true,
                p.text_primary,
                false,
            );
            draw_text(
                g,
                family,
                sub,
                (card_x + 14.0) * s,
                442.0 * s,
                148.0 * s,
                18.0 * s,
                11.5 * s,
                false,
                p.text_secondary,
                false,
            );
        }

        // --- Bottom Action Bar ---
        for hr in &state.hit_rects {
            match hr.id {
                ButtonId::Refresh => {
                    let lbl = if state.is_fetching {
                        "Reading..."
                    } else {
                        "Refresh"
                    };
                    let bg = if state.hovered_btn == Some(ButtonId::Refresh) {
                        p.accent_orange_hover
                    } else {
                        p.accent_orange
                    };
                    draw_pill_btn(g, family, hr, s, lbl, bg, argb(0xFF, 0xFF, 0xFF), bg, 12.5);
                }
                ButtonId::Auto => {
                    let lbl = format!("Auto: {}", INTERVALS[state.interval_idx].0);
                    let bg = if state.hovered_btn == Some(ButtonId::Auto) {
                        p.btn_hover
                    } else {
                        p.bg_card
                    };
                    draw_pill_btn(g, family, hr, s, &lbl, bg, p.text_secondary, p.border_subtle, 12.0);
                }
                ButtonId::Alert => {
                    let lbl = if state.low_alert_enabled {
                        "Alert: On"
                    } else {
                        "Alert: Off"
                    };
                    let bg = if state.hovered_btn == Some(ButtonId::Alert) {
                        p.btn_hover
                    } else {
                        p.bg_card
                    };
                    let fg = if state.low_alert_enabled {
                        p.text_primary
                    } else {
                        p.text_muted
                    };
                    draw_pill_btn(g, family, hr, s, lbl, bg, fg, p.border_subtle, 12.0);
                }
                _ => {}
            }
        }
    }

    GdipDeleteFontFamily(family);
    GdipDeleteGraphics(g);

    BitBlt(hdc, 0, 0, cw, ch, mem_dc, 0, 0, SRCCOPY);
    SelectObject(mem_dc, old_bmp);
    DeleteObject(bmp);
    DeleteDC(mem_dc);

    EndPaint(state.hwnd, &ps);
}

unsafe fn create_tray_icon(pct: Option<u8>, charging: bool, connected: bool) -> HICON {
    let size = 32;
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            biHeight: -size,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        },
        bmiColors: [std::mem::zeroed(); 1],
    };

    let screen_dc = GetDC(null_mut());
    let mem_dc = CreateCompatibleDC(screen_dc);
    let mut bits: *mut std::ffi::c_void = null_mut();
    let color_bmp: HBITMAP = CreateDIBSection(screen_dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    let old_bmp = SelectObject(mem_dc, color_bmp);

    let mut g: *mut GpGraphics = null_mut();
    GdipCreateFromHDC(mem_dc, &mut g);
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetTextRenderingHint(g, TextRenderingHintClearTypeGridFit);

    let bg_col = if !connected {
        argb(0x64, 0x74, 0x8B)
    } else if charging {
        argb(0x0E, 0xA5, 0xE9)
    } else {
        match pct {
            None => argb(0x64, 0x74, 0x8B),
            Some(v) if v > 45 => argb(0x10, 0xB9, 0x81),
            Some(v) if v > 20 => argb(0xF5, 0x9E, 0x0B),
            Some(_) => argb(0xEF, 0x44, 0x44),
        }
    };

    draw_round_box(g, 1.0, 1.0, 30.0, 30.0, 7.0, bg_col, None);

    let mut family: *mut GpFontFamily = null_mut();
    let fname = to_wide("Segoe UI");
    GdipCreateFontFamilyFromName(fname.as_ptr(), null_mut(), &mut family);

    let label = match pct {
        Some(v) => format!("{v}"),
        None => "--".to_string(),
    };
    let font_px = if label.len() >= 3 { 12.0 } else { 15.5 };
    draw_text(
        g,
        family,
        &label,
        0.0,
        0.0,
        32.0,
        32.0,
        font_px,
        true,
        argb(0xFF, 0xFF, 0xFF),
        true,
    );

    GdipDeleteFontFamily(family);
    GdipDeleteGraphics(g);

    SelectObject(mem_dc, old_bmp);
    DeleteDC(mem_dc);
    ReleaseDC(null_mut(), screen_dc);

    let mask_bmp = CreateBitmap(size, size, 1, 1, null());
    let ii = ICONINFO {
        fIcon: 1,
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: mask_bmp,
        hbmColor: color_bmp,
    };
    let hicon = CreateIconIndirect(&ii);

    DeleteObject(mask_bmp);
    DeleteObject(color_bmp);
    hicon
}

unsafe fn show_tray_menu(hwnd: HWND) {
    let menu = CreatePopupMenu();
    let w_show = to_wide("Show Window");
    let w_ref = to_wide("Refresh Battery");
    let w_quit = to_wide("Quit");
    AppendMenuW(menu, MF_STRING, MENU_SHOW, w_show.as_ptr());
    AppendMenuW(menu, MF_STRING, MENU_REFRESH, w_ref.as_ptr());
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    AppendMenuW(menu, MF_STRING, MENU_QUIT, w_quit.as_ptr());

    let mut pt: POINT = std::mem::zeroed();
    GetCursorPos(&mut pt);
    SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(
        menu,
        TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD,
        pt.x,
        pt.y,
        0,
        hwnd,
        null(),
    );
    DestroyMenu(menu);

    match cmd as usize {
        MENU_SHOW => {
            ShowWindow(hwnd, SW_RESTORE);
            SetForegroundWindow(hwnd);
        }
        MENU_REFRESH => {
            STATE.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    st.trigger_refresh();
                }
            });
        }
        MENU_QUIT => {
            windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd);
        }
        _ => {}
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CREATE => {
            let screen_dc = GetDC(hwnd);
            let dpi = GetDeviceCaps(screen_dc, LOGPIXELSY as i32) as f32;
            ReleaseDC(hwnd, screen_dc);
            let scale = (dpi / 96.0).max(1.0);

            let mut st = AppState::new(hwnd, scale);
            apply_titlebar_theme(hwnd, st.theme == ThemeMode::Dark);
            st.update_tray();
            st.start_event_listener();
            st.trigger_refresh();
            // SND_ASYNC (0x0001) | SND_NODEFAULT (0x0002) | SND_MEMORY (0x0004)
            PlaySoundW(GOOD_BOY_WAV.as_ptr(), null_mut(), 0x0007);
            STATE.with(|cell| {
                *cell.borrow_mut() = Some(st);
            });
            0
        }
        WM_SYSCOMMAND => {
            if (wparam & 0xFFF0) == SC_MINIMIZE as usize {
                ShowWindow(hwnd, SW_HIDE);
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_TRAYICON => {
            let ev = (lparam & 0xFFFF) as u32;
            if ev == WM_LBUTTONUP || ev == WM_LBUTTONDBLCLK {
                ShowWindow(hwnd, SW_RESTORE);
                SetForegroundWindow(hwnd);
            } else if ev == WM_RBUTTONUP {
                show_tray_menu(hwnd);
            }
            0
        }
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            STATE.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    paint_window(st);
                }
            });
            0
        }
        WM_BATTERY_RESULT => {
            STATE.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    st.handle_result();
                }
            });
            0
        }
        WM_BATTERY_EVENT => {
            STATE.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    st.handle_event();
                }
            });
            0
        }
        WM_TIMER => {
            if wparam == TIMER_AUTO_ID {
                STATE.with(|cell| {
                    if let Some(st) = cell.borrow_mut().as_mut() {
                        st.trigger_refresh();
                    }
                });
            }
            0
        }
        WM_MOUSEMOVE => {
            let lx = (lparam & 0xFFFF) as i16 as f32;
            let ly = ((lparam >> 16) & 0xFFFF) as i16 as f32;
            STATE.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    if !st.tracking_mouse {
                        let mut tme = TRACKMOUSEEVENT {
                            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: hwnd,
                            dwHoverTime: 0,
                        };
                        TrackMouseEvent(&mut tme);
                        st.tracking_mouse = true;
                    }
                    let px = lx / st.scale;
                    let py = ly / st.scale;
                    let hit = st.hit_rects.iter().find(|r| r.contains(px, py)).map(|r| r.id);
                    if hit != st.hovered_btn {
                        st.hovered_btn = hit;
                        st.invalidate();
                    }
                }
            });
            0
        }
        WM_MOUSELEAVE => {
            STATE.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    st.tracking_mouse = false;
                    if st.hovered_btn.is_some() {
                        st.hovered_btn = None;
                        st.invalidate();
                    }
                }
            });
            0
        }
        WM_SETCURSOR => {
            let over_btn = STATE.with(|cell| {
                cell.borrow()
                    .as_ref()
                    .map(|st| st.hovered_btn.is_some())
                    .unwrap_or(false)
            });
            if over_btn && ((lparam & 0xFFFF) as u32 == 1) {
                SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                return 1;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_LBUTTONDOWN => {
            let lx = (lparam & 0xFFFF) as i16 as f32;
            let ly = ((lparam >> 16) & 0xFFFF) as i16 as f32;
            STATE.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    let px = lx / st.scale;
                    let py = ly / st.scale;
                    if let Some(id) = st.hit_rects.iter().find(|r| r.contains(px, py)).map(|r| r.id)
                    {
                        match id {
                            ButtonId::Theme => st.toggle_theme(),
                            ButtonId::Mini | ButtonId::Expand => st.toggle_mini(),
                            ButtonId::Refresh => st.trigger_refresh(),
                            ButtonId::Auto => st.cycle_interval(),
                            ButtonId::Alert => {
                                st.low_alert_enabled = !st.low_alert_enabled;
                                st.invalidate();
                            }
                        }
                    }
                }
            });
            0
        }
        WM_KEYDOWN => {
            let vk = wparam as u32;
            STATE.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    match vk {
                        0x74 | 0x52 => st.trigger_refresh(), // F5 or R
                        0x4D => st.toggle_mini(),            // M
                        0x54 => st.toggle_theme(),           // T
                        _ => {}
                    }
                }
            });
            0
        }
        WM_CLOSE => {
            let msg_txt = to_wide(
                "Minimize to the system tray instead of quitting?\n\nYes = Minimize to tray\nNo = Quit app\nCancel = Stay open",
            );
            let title_txt = to_wide("Attack Shark Battery Monitor");
            let res = MessageBoxW(
                hwnd,
                msg_txt.as_ptr(),
                title_txt.as_ptr(),
                MB_YESNOCANCEL | MB_ICONQUESTION,
            );
            if res == IDYES {
                ShowWindow(hwnd, SW_HIDE);
            } else if res == IDNO {
                windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd);
            }
            0
        }
        WM_DESTROY => {
            STATE.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    st.remove_tray();
                }
            });
            KillTimer(hwnd, TIMER_AUTO_ID);
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn run_gui() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        let mut gdi_token: usize = 0;
        let startup = GdiplusStartupInput {
            GdiplusVersion: 1,
            DebugEventCallback: 0,
            SuppressBackgroundThread: 0,
            SuppressExternalCodecs: 0,
        };
        if GdiplusStartup(&mut gdi_token, &startup, null_mut()) != 0 {
            return;
        }

        let hinstance = GetModuleHandleW(null());
        let cls_name = to_wide("AttackSharkBatteryMonitorWnd");
        let title = to_wide("Attack Shark Battery Monitor");

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: null_mut(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: cls_name.as_ptr(),
            hIconSm: null_mut(),
        };
        RegisterClassExW(&wc);

        let screen_dc = GetDC(null_mut());
        let dpi = GetDeviceCaps(screen_dc, LOGPIXELSY as i32) as f32;
        ReleaseDC(null_mut(), screen_dc);
        let scale = (dpi / 96.0).max(1.0);
        let (ww, wh) = calc_window_size(
            (NORMAL_W as f32 * scale) as i32,
            (NORMAL_H as f32 * scale) as i32,
        );

        let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let hwnd = CreateWindowExW(
            WS_EX_APPWINDOW,
            cls_name.as_ptr(),
            title.as_ptr(),
            style,
            200,
            160,
            ww,
            wh,
            null_mut(),
            null_mut(),
            hinstance,
            null(),
        );

        if !hwnd.is_null() {
            let icon_path = to_wide(r"C:\Program Files (x86)\Attack Shark Software\Icon.ico");
            let hicon = LoadImageW(
                null_mut(),
                icon_path.as_ptr(),
                IMAGE_ICON,
                0,
                0,
                LR_LOADFROMFILE | LR_DEFAULTSIZE,
            );
            if !hicon.is_null() {
                SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, hicon as isize);
                SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, hicon as isize);
            }

            ShowWindow(hwnd, SW_SHOW);
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        GdiplusShutdown(gdi_token);
    }
}
