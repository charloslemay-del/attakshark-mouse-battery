use crate::battery::{query_mouse_battery, BatteryInfo};
use chrono::Local;
use eframe::egui::{
    self, Align, Color32, FontId, Layout, Pos2, Rect, Rounding, Stroke, Vec2,
};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(target_os = "windows")]
use windows_sys::Win32::System::Diagnostics::Debug::MessageBeep;
#[cfg(target_os = "windows")]
use windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONEXCLAMATION;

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

struct Palette {
    bg_app: Color32,
    bg_card: Color32,
    bg_card_alt: Color32,
    border_card: Color32,
    border_subtle: Color32,
    text_primary: Color32,
    text_secondary: Color32,
    text_muted: Color32,
    accent_orange: Color32,
    accent_blue: Color32,
    green: Color32,
    amber: Color32,
    red: Color32,
    cyan: Color32,
    track: Color32,
    badge_ok: (Color32, Color32, Color32),
    badge_chg: (Color32, Color32, Color32),
    badge_wait: (Color32, Color32, Color32),
    badge_disc: (Color32, Color32, Color32),
}

fn palette(mode: ThemeMode) -> Palette {
    match mode {
        ThemeMode::Light => Palette {
            bg_app: Color32::from_rgb(0xF1, 0xF5, 0xF9),
            bg_card: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            bg_card_alt: Color32::from_rgb(0xF8, 0xFA, 0xFC),
            border_card: Color32::from_rgb(0xE2, 0xE8, 0xF0),
            border_subtle: Color32::from_rgb(0xCB, 0xD5, 0xE1),
            text_primary: Color32::from_rgb(0x0F, 0x17, 0x2A),
            text_secondary: Color32::from_rgb(0x47, 0x55, 0x69),
            text_muted: Color32::from_rgb(0x94, 0xA3, 0xB8),
            accent_orange: Color32::from_rgb(0xFF, 0x6B, 0x2B),
            accent_blue: Color32::from_rgb(0x25, 0x63, 0xEB),
            green: Color32::from_rgb(0x10, 0xB9, 0x81),
            amber: Color32::from_rgb(0xF5, 0x9E, 0x0B),
            red: Color32::from_rgb(0xEF, 0x44, 0x44),
            cyan: Color32::from_rgb(0x0E, 0xA5, 0xE9),
            track: Color32::from_rgb(0xE2, 0xE8, 0xF0),
            badge_ok: (
                Color32::from_rgb(0xEC, 0xFD, 0xF5),
                Color32::from_rgb(0x05, 0x96, 0x69),
                Color32::from_rgb(0x10, 0xB9, 0x81),
            ),
            badge_chg: (
                Color32::from_rgb(0xF0, 0xF9, 0xFF),
                Color32::from_rgb(0x02, 0x84, 0xC7),
                Color32::from_rgb(0x0E, 0xA5, 0xE9),
            ),
            badge_wait: (
                Color32::from_rgb(0xFF, 0xFB, 0xEB),
                Color32::from_rgb(0xD9, 0x77, 0x06),
                Color32::from_rgb(0xF5, 0x9E, 0x0B),
            ),
            badge_disc: (
                Color32::from_rgb(0xFE, 0xF2, 0xF2),
                Color32::from_rgb(0xDC, 0x26, 0x26),
                Color32::from_rgb(0xEF, 0x44, 0x44),
            ),
        },
        ThemeMode::Dark => Palette {
            bg_app: Color32::from_rgb(0x0B, 0x0F, 0x17),
            bg_card: Color32::from_rgb(0x13, 0x1A, 0x26),
            bg_card_alt: Color32::from_rgb(0x1A, 0x22, 0x32),
            border_card: Color32::from_rgb(0x1F, 0x29, 0x37),
            border_subtle: Color32::from_rgb(0x2B, 0x35, 0x44),
            text_primary: Color32::from_rgb(0xF8, 0xFA, 0xFC),
            text_secondary: Color32::from_rgb(0x94, 0xA3, 0xB8),
            text_muted: Color32::from_rgb(0x64, 0x74, 0x8B),
            accent_orange: Color32::from_rgb(0xF9, 0x73, 0x16),
            accent_blue: Color32::from_rgb(0x3B, 0x82, 0xF6),
            green: Color32::from_rgb(0x10, 0xB9, 0x81),
            amber: Color32::from_rgb(0xF5, 0x9E, 0x0B),
            red: Color32::from_rgb(0xEF, 0x44, 0x44),
            cyan: Color32::from_rgb(0x06, 0xB6, 0xD4),
            track: Color32::from_rgb(0x1E, 0x29, 0x3B),
            badge_ok: (
                Color32::from_rgb(0x0F, 0x29, 0x22),
                Color32::from_rgb(0x10, 0xB9, 0x81),
                Color32::from_rgb(0x10, 0xB9, 0x81),
            ),
            badge_chg: (
                Color32::from_rgb(0x0F, 0x29, 0x33),
                Color32::from_rgb(0x06, 0xB6, 0xD4),
                Color32::from_rgb(0x06, 0xB6, 0xD4),
            ),
            badge_wait: (
                Color32::from_rgb(0x29, 0x22, 0x11),
                Color32::from_rgb(0xF5, 0x9E, 0x0B),
                Color32::from_rgb(0xF5, 0x9E, 0x0B),
            ),
            badge_disc: (
                Color32::from_rgb(0x2A, 0x15, 0x19),
                Color32::from_rgb(0xEF, 0x44, 0x44),
                Color32::from_rgb(0xEF, 0x44, 0x44),
            ),
        },
    }
}

const INTERVALS: [(&str, u64); 3] = [("Off", 0), ("1m", 60), ("5m", 300)];

pub struct BatteryApp {
    theme: ThemeMode,
    always_on_top: bool,
    mini_mode: bool,
    low_alert_enabled: bool,
    low_alert_triggered: bool,
    interval_idx: usize,
    last_refresh: Instant,
    last_updated_str: String,
    is_fetching: bool,
    rx: Option<Receiver<BatteryInfo>>,
    last_info: Option<BatteryInfo>,
    history: Vec<(String, u8)>,
    cache_path: PathBuf,
}

impl BatteryApp {
    pub fn new() -> Self {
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

        let mut app = Self {
            theme,
            always_on_top: false,
            mini_mode: false,
            low_alert_enabled: true,
            low_alert_triggered: false,
            interval_idx: 0,
            last_refresh: Instant::now(),
            last_updated_str: "--:--:--".to_string(),
            is_fetching: false,
            rx: None,
            last_info: None,
            history,
            cache_path,
        };
        app.trigger_refresh();
        app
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
        self.last_refresh = Instant::now();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        thread::spawn(move || {
            let info = query_mouse_battery();
            let _ = tx.send(info);
        });
    }

    fn poll_worker(&mut self) {
        if let Some(rx) = &self.rx {
            if let Ok(info) = rx.try_recv() {
                self.is_fetching = false;
                self.rx = None;
                let now = Local::now().format("%H:%M:%S").to_string();
                self.last_updated_str = now.clone();

                if info.connected {
                    if let Some(pct) = info.percentage {
                        if info.charging {
                            self.low_alert_triggered = false;
                        } else if pct <= 20 {
                            if self.low_alert_enabled && !self.low_alert_triggered {
                                self.low_alert_triggered = true;
                                #[cfg(target_os = "windows")]
                                unsafe {
                                    MessageBeep(MB_ICONEXCLAMATION);
                                }
                            }
                        } else {
                            self.low_alert_triggered = false;
                        }

                        if self.history.last().map(|(_, p)| *p) != Some(pct) {
                            self.history.push((now.clone(), pct));
                            if self.history.len() > 20 {
                                self.history.remove(0);
                            }
                            self.save_state(Some(&now), Some(pct));
                        }
                    }
                }
                self.last_info = Some(info);
            }
        }
    }

    fn color_for_pct(&self, p: &Palette, pct: Option<u8>, charging: bool) -> Color32 {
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

    fn toggle_mini(&mut self, ctx: &egui::Context) {
        self.mini_mode = !self.mini_mode;
        let size = if self.mini_mode {
            Vec2::new(260.0, 94.0)
        } else {
            Vec2::new(404.0, 540.0)
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
    }

    fn toggle_pin(&mut self, ctx: &egui::Context) {
        self.always_on_top = !self.always_on_top;
        let level = if self.always_on_top {
            egui::WindowLevel::AlwaysOnTop
        } else {
            egui::WindowLevel::Normal
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
    }

    fn toggle_theme(&mut self) {
        self.theme = match self.theme {
            ThemeMode::Light => ThemeMode::Dark,
            ThemeMode::Dark => ThemeMode::Light,
        };
        self.save_state(None, None);
    }

    fn draw_arc_ring(
        painter: &egui::Painter,
        center: Pos2,
        radius: f32,
        start_deg: f32,
        sweep_deg: f32,
        stroke: Stroke,
    ) {
        let steps = ((sweep_deg.abs() / 3.0).ceil() as usize).max(2);
        let pts: Vec<Pos2> = (0..=steps)
            .map(|i| {
                let frac = i as f32 / steps as f32;
                let ang = (start_deg + sweep_deg * frac).to_radians();
                Pos2::new(center.x + radius * ang.cos(), center.y - radius * ang.sin())
            })
            .collect();
        painter.add(egui::Shape::line(pts, stroke));
    }

    fn pill_button(
        ui: &mut egui::Ui,
        label: &str,
        size: Vec2,
        bg: Color32,
        fg: Color32,
        border: Color32,
    ) -> egui::Response {
        let btn = egui::Button::new(egui::RichText::new(label).size(12.5).strong().color(fg))
            .fill(bg)
            .stroke(Stroke::new(1.0_f32, border))
            .rounding(Rounding::same(10.0))
            .min_size(size);
        ui.add(btn)
    }

    fn render_mini(&mut self, ctx: &egui::Context, p: &Palette) {
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(p.bg_app).inner_margin(8.0))
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(p.bg_card)
                    .stroke(Stroke::new(1.0_f32, p.border_card))
                    .rounding(Rounding::same(14.0))
                    .inner_margin(12.0)
                    .show(ui, |ui| {
                        let (pct, charging, status_str) = match &self.last_info {
                            None => (None, false, "Checking...".to_string()),
                            Some(info) if !info.connected => (None, false, "Disconnected".to_string()),
                            Some(info) => {
                                let conn = info
                                    .connection_type
                                    .clone()
                                    .unwrap_or_else(|| "2.4G".to_string());
                                if info.percentage.is_none() {
                                    if info.source == "waiting_for_event" {
                                        if let Some((_, last_p)) = self.history.last() {
                                            (Some(*last_p), info.charging, "Last known".to_string())
                                        } else {
                                            (None, info.charging, "Waiting...".to_string())
                                        }
                                    } else {
                                        (None, info.charging, "Sync...".to_string())
                                    }
                                } else if info.charging {
                                    (info.percentage, true, "Charging".to_string())
                                } else {
                                    (info.percentage, false, conn)
                                }
                            }
                        };

                        let color = self.color_for_pct(p, pct, charging);
                        ui.horizontal(|ui| {
                            let pct_txt = pct.map(|v| format!("{v}%")).unwrap_or_else(|| "--%".into());
                            ui.label(
                                egui::RichText::new(pct_txt)
                                    .font(FontId::proportional(24.0))
                                    .strong()
                                    .color(color),
                            );
                            ui.add_space(6.0);
                            ui.label(
                                egui::RichText::new(status_str)
                                    .size(12.5)
                                    .color(p.text_secondary),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if Self::pill_button(
                                    ui,
                                    "Expand",
                                    Vec2::new(56.0, 24.0),
                                    p.bg_card_alt,
                                    p.text_primary,
                                    p.border_subtle,
                                )
                                .clicked()
                                {
                                    self.toggle_mini(ctx);
                                }
                            });
                        });

                        ui.add_space(6.0);
                        let (rect, _) =
                            ui.allocate_exact_size(Vec2::new(ui.available_width(), 8.0), egui::Sense::hover());
                        ui.painter()
                            .rect_filled(rect, Rounding::same(4.0), p.track);
                        if let Some(v) = pct {
                            if v > 0 {
                                let w = (rect.width() * (v as f32 / 100.0)).max(8.0);
                                let fill_rect =
                                    Rect::from_min_size(rect.min, Vec2::new(w, rect.height()));
                                ui.painter()
                                    .rect_filled(fill_rect, Rounding::same(4.0), color);
                            }
                        }
                    });
            });
    }
}

impl eframe::App for BatteryApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_worker();

        let interval_secs = INTERVALS[self.interval_idx].1;
        if interval_secs > 0 && self.last_refresh.elapsed() >= Duration::from_secs(interval_secs) {
            self.trigger_refresh();
        }
        if self.is_fetching {
            ctx.request_repaint_after(Duration::from_millis(50));
        } else if interval_secs > 0 {
            ctx.request_repaint_after(Duration::from_secs(1));
        }

        // Keyboard shortcuts
        if ctx.input(|i| i.key_pressed(egui::Key::F5) || i.key_pressed(egui::Key::R)) {
            self.trigger_refresh();
        }
        if ctx.input(|i| i.key_pressed(egui::Key::P)) {
            self.toggle_pin(ctx);
        }
        if ctx.input(|i| i.key_pressed(egui::Key::M)) {
            self.toggle_mini(ctx);
        }
        if ctx.input(|i| i.key_pressed(egui::Key::T)) {
            self.toggle_theme();
        }

        let p = palette(self.theme);

        if self.mini_mode {
            self.render_mini(ctx, &p);
            return;
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(p.bg_app).inner_margin(20.0))
            .show(ctx, |ui| {
                // --- Header ---
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("ATTACK SHARK")
                            .size(11.5)
                            .strong()
                            .color(p.accent_orange),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if Self::pill_button(
                            ui,
                            "Mini",
                            Vec2::new(54.0, 26.0),
                            p.bg_card,
                            p.text_secondary,
                            p.border_subtle,
                        )
                        .clicked()
                        {
                            self.toggle_mini(ctx);
                        }
                        ui.add_space(6.0);
                        let theme_label = match self.theme {
                            ThemeMode::Light => "Dark",
                            ThemeMode::Dark => "Light",
                        };
                        if Self::pill_button(
                            ui,
                            theme_label,
                            Vec2::new(58.0, 26.0),
                            p.bg_card,
                            p.text_secondary,
                            p.border_subtle,
                        )
                        .clicked()
                        {
                            self.toggle_theme();
                        }
                    });
                });

                let model_title = match &self.last_info {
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
                ui.label(
                    egui::RichText::new(model_title)
                        .size(21.0)
                        .strong()
                        .color(p.text_primary),
                );

                ui.add_space(12.0);

                // --- Determine display state ---
                let (pct, charging, badge_text, subtext, badge_colors, conn_val, conn_sub) =
                    match &self.last_info {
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
                                        if let Some((_, last_p)) = self.history.last() {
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
                                            "Plugged in / Charging Dock (Direct HID)".to_string(),
                                            p.badge_chg,
                                            conn,
                                            "Direct HID".to_string(),
                                        )
                                    } else {
                                        (
                                            Some(v),
                                            false,
                                            conn_upper,
                                            "Operating on Battery (Direct HID)".to_string(),
                                            p.badge_ok,
                                            conn,
                                            "Direct HID".to_string(),
                                        )
                                    }
                                }
                            }
                        }
                    };

                // --- Hero Gauge Card ---
                egui::Frame::none()
                    .fill(p.bg_card)
                    .stroke(Stroke::new(1.0_f32, p.border_card))
                    .rounding(Rounding::same(16.0))
                    .inner_margin(16.0)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.vertical_centered(|ui| {
                            // Status pill badge
                            let (b_bg, b_fg, b_dot) = badge_colors;
                            egui::Frame::none()
                                .fill(b_bg)
                                .rounding(Rounding::same(13.0))
                                .inner_margin(egui::Margin::symmetric(12.0, 5.0))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let (dot_rect, _) = ui.allocate_exact_size(
                                            Vec2::splat(7.0),
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().circle_filled(
                                            dot_rect.center(),
                                            3.5,
                                            b_dot,
                                        );
                                        ui.add_space(4.0);
                                        ui.label(
                                            egui::RichText::new(&badge_text)
                                                .size(11.0)
                                                .strong()
                                                .color(b_fg),
                                        );
                                    });
                                });

                            ui.add_space(10.0);

                            // Circular 270° Arc Gauge
                            let (gauge_rect, _) = ui.allocate_exact_size(
                                Vec2::new(176.0, 162.0),
                                egui::Sense::hover(),
                            );
                            let painter = ui.painter();
                            let center = Pos2::new(gauge_rect.center().x, gauge_rect.center().y + 4.0);
                            let radius = 70.0;

                            Self::draw_arc_ring(
                                painter,
                                center,
                                radius,
                                225.0,
                                -270.0,
                                Stroke::new(13.0_f32, p.track),
                            );

                            let gauge_color = self.color_for_pct(&p, pct, charging);
                            if let Some(v) = pct {
                                if v > 0 {
                                    let sweep = -270.0 * (v.min(100) as f32 / 100.0);
                                    Self::draw_arc_ring(
                                        painter,
                                        center,
                                        radius,
                                        225.0,
                                        sweep,
                                        Stroke::new(13.0_f32, gauge_color),
                                    );
                                }
                            }

                            let pct_str = pct.map(|v| format!("{v}%")).unwrap_or_else(|| "--%".into());
                            painter.text(
                                Pos2::new(center.x, center.y - 6.0),
                                egui::Align2::CENTER_CENTER,
                                pct_str,
                                FontId::proportional(38.0),
                                if pct.is_some() { gauge_color } else { p.text_muted },
                            );
                            let inner_sub = if charging {
                                "Charging"
                            } else if pct.is_some() {
                                "On Battery"
                            } else {
                                ""
                            };
                            painter.text(
                                Pos2::new(center.x, center.y + 26.0),
                                egui::Align2::CENTER_CENTER,
                                inner_sub,
                                FontId::proportional(12.5),
                                p.text_secondary,
                            );

                            ui.add_space(6.0);
                            ui.label(
                                egui::RichText::new(subtext)
                                    .size(12.5)
                                    .color(p.text_secondary),
                            );
                        });
                    });

                ui.add_space(12.0);

                // --- Two-Column Metric Cards ---
                let session_val = if self.history.len() >= 2 {
                    let (_first_t, first_p) = &self.history[0];
                    let (_, cur_p) = &self.history[self.history.len() - 1];
                    let delta = *cur_p as i16 - *first_p as i16;
                    let sign = if delta > 0 { "+" } else { "" };
                    format!("{first_p}% -> {cur_p}% ({sign}{delta}%)")
                } else if let Some((t0, p0)) = self.history.first() {
                    format!("Start {p0}% ({t0})")
                } else {
                    "--".to_string()
                };
                let session_sub = format!("Updated {}", self.last_updated_str);

                ui.columns(2, |cols| {
                    for (idx, (title, val, sub)) in [
                        ("CONNECTION", conn_val.as_str(), conn_sub.as_str()),
                        ("SESSION", session_val.as_str(), session_sub.as_str()),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        egui::Frame::none()
                            .fill(p.bg_card)
                            .stroke(Stroke::new(1.0_f32, p.border_card))
                            .rounding(Rounding::same(14.0))
                            .inner_margin(12.0)
                            .show(&mut cols[idx], |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(
                                    egui::RichText::new(title)
                                        .size(10.5)
                                        .strong()
                                        .color(p.text_muted),
                                );
                                ui.add_space(3.0);
                                ui.label(
                                    egui::RichText::new(val)
                                        .size(13.5)
                                        .strong()
                                        .color(p.text_primary),
                                );
                                ui.add_space(2.0);
                                ui.label(
                                    egui::RichText::new(sub)
                                        .size(11.5)
                                        .color(p.text_secondary),
                                );
                            });
                    }
                });

                ui.add_space(14.0);

                // --- Bottom Action Bar ---
                ui.horizontal(|ui| {
                    let refresh_txt = if self.is_fetching { "Reading..." } else { "Refresh" };
                    if Self::pill_button(
                        ui,
                        refresh_txt,
                        Vec2::new(98.0, 36.0),
                        p.accent_orange,
                        Color32::WHITE,
                        p.accent_orange,
                    )
                    .clicked()
                    {
                        self.trigger_refresh();
                    }

                    ui.add_space(6.0);
                    let auto_txt = format!("Auto: {}", INTERVALS[self.interval_idx].0);
                    if Self::pill_button(
                        ui,
                        &auto_txt,
                        Vec2::new(82.0, 36.0),
                        p.bg_card,
                        p.text_secondary,
                        p.border_subtle,
                    )
                    .clicked()
                    {
                        self.interval_idx = (self.interval_idx + 1) % INTERVALS.len();
                    }

                    ui.add_space(6.0);
                    let alert_txt = if self.low_alert_enabled {
                        "Alert: On"
                    } else {
                        "Alert: Off"
                    };
                    if Self::pill_button(
                        ui,
                        alert_txt,
                        Vec2::new(82.0, 36.0),
                        p.bg_card,
                        if self.low_alert_enabled {
                            p.text_primary
                        } else {
                            p.text_muted
                        },
                        p.border_subtle,
                    )
                    .clicked()
                    {
                        self.low_alert_enabled = !self.low_alert_enabled;
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (pin_txt, pin_bg, pin_fg, pin_bd) = if self.always_on_top {
                            ("Pinned", p.accent_blue, Color32::WHITE, p.accent_blue)
                        } else {
                            ("Pin", p.bg_card, p.text_secondary, p.border_subtle)
                        };
                        if Self::pill_button(
                            ui,
                            pin_txt,
                            Vec2::new(72.0, 36.0),
                            pin_bg,
                            pin_fg,
                            pin_bd,
                        )
                        .clicked()
                        {
                            self.toggle_pin(ctx);
                        }
                    });
                });
            });
    }
}

pub fn run_gui() {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([404.0, 540.0])
            .with_resizable(false),
        ..Default::default()
    };
    let _ = eframe::run_native(
        "Attack Shark Battery Monitor",
        options,
        Box::new(|_cc| Ok(Box::new(BatteryApp::new()))),
    );
}
