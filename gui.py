"""
Modern Dashboard GUI for Universal Attack Shark Mouse Battery Monitor.
Supports both Light and Dark dashboard themes with persistent preference.
"""

import ctypes
from datetime import datetime
import json
import os
import threading
import tkinter as tk
import winsound

from battery_reader import (
    is_driver_installed,
    launch_or_focus_driver,
    query_mouse_battery,
)

THEMES = {
    "light": {
        "dark_titlebar": False,
        "bg_app": "#F1F5F9",
        "bg_card": "#FFFFFF",
        "bg_card_alt": "#F8FAFC",
        "border_card": "#E2E8F0",
        "border_subtle": "#CBD5E1",
        "btn_hover": "#E2E8F0",
        "text_primary": "#0F172A",
        "text_secondary": "#475569",
        "text_muted": "#94A3B8",
        "accent_orange": "#FF6B2B",
        "accent_orange_hover": "#EA580C",
        "accent_blue": "#2563EB",
        "color_green": "#10B981",
        "color_amber": "#F59E0B",
        "color_red": "#EF4444",
        "color_cyan": "#0EA5E9",
        "track_ring": "#E2E8F0",
        "badge_disc": ("#FEF2F2", "#DC2626", "#EF4444"),
        "badge_chg": ("#F0F9FF", "#0284C7", "#0EA5E9"),
        "badge_wait": ("#FFFBEB", "#D97706", "#F59E0B"),
        "badge_ok": ("#ECFDF5", "#059669", "#10B981"),
    },
    "dark": {
        "dark_titlebar": True,
        "bg_app": "#0B0F17",
        "bg_card": "#131A26",
        "bg_card_alt": "#1A2232",
        "border_card": "#1F2937",
        "border_subtle": "#2B3544",
        "btn_hover": "#263145",
        "text_primary": "#F8FAFC",
        "text_secondary": "#94A3B8",
        "text_muted": "#64748B",
        "accent_orange": "#F97316",
        "accent_orange_hover": "#FB923C",
        "accent_blue": "#3B82F6",
        "color_green": "#10B981",
        "color_amber": "#F59E0B",
        "color_red": "#EF4444",
        "color_cyan": "#06B6D4",
        "track_ring": "#1E293B",
        "badge_disc": ("#2A1519", "#EF4444", "#EF4444"),
        "badge_chg": ("#0F2933", "#06B6D4", "#06B6D4"),
        "badge_wait": ("#292211", "#F59E0B", "#F59E0B"),
        "badge_ok": ("#0F2922", "#10B981", "#10B981"),
    },
}


def _enable_dpi_awareness():
    try:
        ctypes.windll.shcore.SetProcessDpiAwareness(1)
    except Exception:
        pass


def _apply_titlebar_theme(window, dark=False):
    try:
        window.update_idletasks()
        hwnd = ctypes.windll.user32.GetParent(window.winfo_id())
        val = ctypes.c_int(1 if dark else 0)
        ctypes.windll.dwmapi.DwmSetWindowAttribute(
            hwnd, 20, ctypes.byref(val), ctypes.sizeof(val)
        )
    except Exception:
        pass


def _draw_rounded_rect(canvas, x1, y1, x2, y2, r, **kwargs):
    points = [
        x1 + r, y1,
        x2 - r, y1,
        x2, y1,
        x2, y1 + r,
        x2, y2 - r,
        x2, y2,
        x2 - r, y2,
        x1 + r, y2,
        x1, y2,
        x1, y2 - r,
        x1, y1 + r,
        x1, y1,
    ]
    return canvas.create_polygon(points, smooth=True, **kwargs)


class RoundedButton(tk.Canvas):
    """Crisp rounded pill button rendered on a Canvas with hover feedback."""

    def __init__(
        self,
        parent,
        text,
        command=None,
        width=92,
        height=34,
        radius=10,
        bg="#FFFFFF",
        hover_bg="#E2E8F0",
        fg="#0F172A",
        border="#CBD5E1",
        font=("Segoe UI", 9, "bold"),
        parent_bg="#F1F5F9",
    ):
        super().__init__(
            parent,
            width=width,
            height=height,
            bg=parent_bg,
            highlightthickness=0,
            cursor="hand2",
        )
        self._btn_w = width
        self._btn_h = height
        self._r = radius
        self._bg = bg
        self._hover_bg = hover_bg
        self._fg = fg
        self._border = border
        self._text = text
        self._font = font
        self._command = command
        self._disabled = False
        self._hovered = False

        self._redraw()
        self.bind("<Enter>", self._on_enter)
        self.bind("<Leave>", self._on_leave)
        self.bind("<Button-1>", self._on_click)

    def _redraw(self):
        self.delete("all")
        fill = self._hover_bg if (self._hovered and not self._disabled) else self._bg
        fg = "#94A3B8" if self._disabled else self._fg
        _draw_rounded_rect(
            self,
            1,
            1,
            self._btn_w - 1,
            self._btn_h - 1,
            self._r,
            fill=fill,
            outline=self._border,
            width=1,
        )
        self.create_text(
            self._btn_w // 2,
            self._btn_h // 2,
            text=self._text,
            fill=fg,
            font=self._font,
        )

    def config_button(
        self, text=None, bg=None, hover_bg=None, fg=None, border=None, parent_bg=None, disabled=None
    ):
        if text is not None:
            self._text = text
        if bg is not None:
            self._bg = bg
        if hover_bg is not None:
            self._hover_bg = hover_bg
        if fg is not None:
            self._fg = fg
        if border is not None:
            self._border = border
        if parent_bg is not None:
            self.configure(bg=parent_bg)
        if disabled is not None:
            self._disabled = disabled
            self.config(cursor="" if disabled else "hand2")
        self._redraw()

    def _on_enter(self, _):
        self._hovered = True
        self._redraw()

    def _on_leave(self, _):
        self._hovered = False
        self._redraw()

    def _on_click(self, _):
        if not self._disabled and self._command:
            self._command()


class MouseBatteryApp(tk.Tk):
    INTERVAL_OPTIONS = [
        ("Off", 0),
        ("1m", 60000),
        ("5m", 300000),
    ]

    def __init__(self):
        _enable_dpi_awareness()
        super().__init__()

        self.theme_name = "light"
        self.always_on_top = False
        self.mini_mode = False
        self.low_alert_enabled = True
        self._low_alert_triggered = False
        self.interval_idx = 0
        self.refresh_interval_ms = self.INTERVAL_OPTIONS[0][1]

        self._after_id = None
        self._is_fetching = False
        self.history = []
        self.last_info = None
        self._cache_path = os.path.join(
            os.environ.get("LOCALAPPDATA", os.path.expanduser("~")),
            "MouseBatteryMonitor",
            "last_state.json",
        )
        self._load_cached_state()

        t = self.theme
        self.title("Attack Shark Battery Monitor")
        self.geometry("404x540")
        self.resizable(False, False)
        self.configure(bg=t["bg_app"])
        _apply_titlebar_theme(self, dark=t["dark_titlebar"])

        icon_path = r"C:\Program Files (x86)\Attack Shark Software\Icon.ico"
        if os.path.isfile(icon_path):
            try:
                self.iconbitmap(icon_path)
            except Exception:
                pass

        self.protocol("WM_DELETE_WINDOW", self._on_close)

        self._build_ui()
        self._bind_shortcuts()
        self.refresh_battery()

    @property
    def theme(self):
        return THEMES[self.theme_name]

    def _load_cached_state(self):
        try:
            if os.path.isfile(self._cache_path):
                with open(self._cache_path, "r", encoding="utf-8") as f:
                    data = json.load(f)
                if data.get("theme") in THEMES:
                    self.theme_name = data["theme"]
                pct = data.get("percentage")
                ts = data.get("timestamp")
                if isinstance(pct, int) and 0 <= pct <= 100 and ts:
                    self.history.append((ts, pct))
        except Exception:
            pass

    def _save_cached_state(self, ts=None, pct=None):
        try:
            data = {}
            if os.path.isfile(self._cache_path):
                with open(self._cache_path, "r", encoding="utf-8") as f:
                    data = json.load(f)
            data["theme"] = self.theme_name
            if ts is not None and pct is not None:
                data["timestamp"] = ts
                data["percentage"] = pct
            os.makedirs(os.path.dirname(self._cache_path), exist_ok=True)
            with open(self._cache_path, "w", encoding="utf-8") as f:
                json.dump(data, f)
        except Exception:
            pass

    def _on_close(self):
        if self._after_id is not None:
            self.after_cancel(self._after_id)
        self.destroy()

    def _bind_shortcuts(self):
        self.bind("<F5>", lambda e: self.refresh_battery())
        self.bind("<r>", lambda e: self.refresh_battery())
        self.bind("<p>", lambda e: self.toggle_pin())
        self.bind("<m>", lambda e: self.toggle_mini_mode())
        self.bind("<t>", lambda e: self.toggle_theme())

    def _build_ui(self):
        t = self.theme

        # --- Header ---
        self.top_frame = tk.Frame(self, bg=t["bg_app"], padx=20, pady=16)
        self.top_frame.pack(fill=tk.X)

        self.header_row = tk.Frame(self.top_frame, bg=t["bg_app"])
        self.header_row.pack(fill=tk.X)

        self.brand_label = tk.Label(
            self.header_row,
            text="ATTACK SHARK",
            font=("Segoe UI", 9, "bold"),
            fg=t["accent_orange"],
            bg=t["bg_app"],
        )
        self.brand_label.pack(side=tk.LEFT)

        self.mini_btn = RoundedButton(
            self.header_row,
            text="Mini",
            width=54,
            height=26,
            radius=8,
            bg=t["bg_card"],
            hover_bg=t["btn_hover"],
            fg=t["text_secondary"],
            border=t["border_subtle"],
            parent_bg=t["bg_app"],
            font=("Segoe UI", 8, "bold"),
            command=self.toggle_mini_mode,
        )
        self.mini_btn.pack(side=tk.RIGHT)

        self.theme_btn = RoundedButton(
            self.header_row,
            text="Dark" if self.theme_name == "light" else "Light",
            width=60,
            height=26,
            radius=8,
            bg=t["bg_card"],
            hover_bg=t["btn_hover"],
            fg=t["text_secondary"],
            border=t["border_subtle"],
            parent_bg=t["bg_app"],
            font=("Segoe UI", 8, "bold"),
            command=self.toggle_theme,
        )
        self.theme_btn.pack(side=tk.RIGHT, padx=(0, 6))

        self.model_label = tk.Label(
            self.top_frame,
            text="Universal Wireless Mouse",
            font=("Segoe UI", 16, "bold"),
            fg=t["text_primary"],
            bg=t["bg_app"],
        )
        self.model_label.pack(anchor="w", pady=(2, 0))

        # --- Hero Gauge Card ---
        self.hero_canvas = tk.Canvas(
            self,
            width=364,
            height=268,
            bg=t["bg_app"],
            highlightthickness=0,
        )
        self.hero_canvas.pack(padx=20, pady=(0, 12))

        self._draw_hero_gauge(None, False, "CHECKING", "Reading device...", "waiting")

        # Driver Action Button
        self.driver_btn = RoundedButton(
            self,
            text="Open Attack Shark Driver",
            width=210,
            height=32,
            radius=10,
            bg=t["bg_card"],
            hover_bg=t["btn_hover"],
            fg=t["text_primary"],
            border=t["border_subtle"],
            parent_bg=t["bg_app"],
            command=self._on_open_driver,
        )

        # --- Two-Column Metric Cards ---
        self.metrics_frame = tk.Frame(self, bg=t["bg_app"], padx=20)
        self.metrics_frame.pack(fill=tk.X, pady=(0, 12))

        self.conn_card = tk.Canvas(
            self.metrics_frame, width=176, height=84, bg=t["bg_app"], highlightthickness=0
        )
        self.conn_card.pack(side=tk.LEFT)

        self.session_card = tk.Canvas(
            self.metrics_frame, width=176, height=84, bg=t["bg_app"], highlightthickness=0
        )
        self.session_card.pack(side=tk.RIGHT)

        self._draw_metric_card(self.conn_card, "CONNECTION", "--", "Scanning HID...")
        self._draw_metric_card(self.session_card, "SESSION", "--", "Updated --:--:--")

        # --- Bottom Rounded Action Bar ---
        self.bottom_frame = tk.Frame(self, bg=t["bg_app"], padx=20, pady=12)
        self.bottom_frame.pack(fill=tk.X, side=tk.BOTTOM)

        self.refresh_btn = RoundedButton(
            self.bottom_frame,
            text="Refresh",
            width=102,
            height=36,
            radius=10,
            bg=t["accent_orange"],
            hover_bg=t["accent_orange_hover"],
            fg="#FFFFFF",
            border=t["accent_orange"],
            parent_bg=t["bg_app"],
            font=("Segoe UI", 9, "bold"),
            command=self.refresh_battery,
        )
        self.refresh_btn.pack(side=tk.LEFT)

        self.interval_btn = RoundedButton(
            self.bottom_frame,
            text="Auto: Off",
            width=82,
            height=36,
            radius=10,
            bg=t["bg_card"],
            hover_bg=t["btn_hover"],
            fg=t["text_secondary"],
            border=t["border_subtle"],
            parent_bg=t["bg_app"],
            command=self.cycle_interval,
        )
        self.interval_btn.pack(side=tk.LEFT, padx=(8, 0))

        self.alert_btn = RoundedButton(
            self.bottom_frame,
            text="Alert: On",
            width=82,
            height=36,
            radius=10,
            bg=t["bg_card"],
            hover_bg=t["btn_hover"],
            fg=t["text_primary"],
            border=t["border_subtle"],
            parent_bg=t["bg_app"],
            command=self.toggle_alert,
        )
        self.alert_btn.pack(side=tk.LEFT, padx=(8, 0))

        self.pin_btn = RoundedButton(
            self.bottom_frame,
            text="Pin",
            width=74,
            height=36,
            radius=10,
            bg=t["bg_card"],
            hover_bg=t["btn_hover"],
            fg=t["text_secondary"],
            border=t["border_subtle"],
            parent_bg=t["bg_app"],
            command=self.toggle_pin,
        )
        self.pin_btn.pack(side=tk.RIGHT)

        # --- Mini Mode Frame ---
        self.mini_frame = tk.Canvas(
            self, width=248, height=82, bg=t["bg_app"], highlightthickness=0
        )
        self.mini_frame.bind("<Button-1>", self._on_mini_click)
        self._draw_mini_card(None, False, "Checking...")

    def toggle_theme(self):
        self.theme_name = "dark" if self.theme_name == "light" else "light"
        self._save_cached_state()
        self._apply_theme()

    def _apply_theme(self):
        t = self.theme
        self.configure(bg=t["bg_app"])
        _apply_titlebar_theme(self, dark=t["dark_titlebar"])

        self.top_frame.configure(bg=t["bg_app"])
        self.header_row.configure(bg=t["bg_app"])
        self.brand_label.configure(bg=t["bg_app"], fg=t["accent_orange"])
        self.model_label.configure(bg=t["bg_app"], fg=t["text_primary"])
        self.metrics_frame.configure(bg=t["bg_app"])
        self.bottom_frame.configure(bg=t["bg_app"])

        self.hero_canvas.configure(bg=t["bg_app"])
        self.conn_card.configure(bg=t["bg_app"])
        self.session_card.configure(bg=t["bg_app"])
        self.mini_frame.configure(bg=t["bg_app"])

        self.theme_btn.config_button(
            text="Dark" if self.theme_name == "light" else "Light",
            bg=t["bg_card"],
            hover_bg=t["btn_hover"],
            fg=t["text_secondary"],
            border=t["border_subtle"],
            parent_bg=t["bg_app"],
        )
        self.mini_btn.config_button(
            bg=t["bg_card"],
            hover_bg=t["btn_hover"],
            fg=t["text_secondary"],
            border=t["border_subtle"],
            parent_bg=t["bg_app"],
        )
        self.driver_btn.config_button(
            bg=t["bg_card"],
            hover_bg=t["btn_hover"],
            fg=t["text_primary"],
            border=t["border_subtle"],
            parent_bg=t["bg_app"],
        )
        self.refresh_btn.config_button(
            bg=t["accent_orange"],
            hover_bg=t["accent_orange_hover"],
            border=t["accent_orange"],
            parent_bg=t["bg_app"],
        )
        self.interval_btn.config_button(
            bg=t["bg_card"],
            hover_bg=t["btn_hover"],
            fg=t["text_secondary"],
            border=t["border_subtle"],
            parent_bg=t["bg_app"],
        )
        self.alert_btn.config_button(
            bg=t["bg_card"],
            hover_bg=t["btn_hover"],
            fg=t["text_primary"] if self.low_alert_enabled else t["text_muted"],
            border=t["border_subtle"],
            parent_bg=t["bg_app"],
        )
        if self.always_on_top:
            self.pin_btn.config_button(
                bg=t["accent_blue"],
                hover_bg="#60A5FA",
                fg="#FFFFFF",
                border=t["accent_blue"],
                parent_bg=t["bg_app"],
            )
        else:
            self.pin_btn.config_button(
                bg=t["bg_card"],
                hover_bg=t["btn_hover"],
                fg=t["text_secondary"],
                border=t["border_subtle"],
                parent_bg=t["bg_app"],
            )

        if self.last_info:
            self._update_ui_with_info(self.last_info)
        else:
            self._draw_hero_gauge(None, False, "CHECKING", "Reading device...", "waiting")
            self._draw_metric_card(self.conn_card, "CONNECTION", "--", "Scanning HID...")
            self._draw_metric_card(self.session_card, "SESSION", "--", "Updated --:--:--")
            self._draw_mini_card(None, False, "Checking...")

    def _draw_hero_gauge(self, pct, is_charging, badge_text, subtext, state="ok"):
        t = self.theme
        c = self.hero_canvas
        c.delete("all")
        _draw_rounded_rect(
            c, 1, 1, 363, 267, 16, fill=t["bg_card"], outline=t["border_card"], width=1
        )

        if state == "disconnected":
            b_bg, b_fg, dot = t["badge_disc"]
        elif is_charging:
            b_bg, b_fg, dot = t["badge_chg"]
        elif pct is None:
            b_bg, b_fg, dot = t["badge_wait"]
        else:
            b_bg, b_fg, dot = t["badge_ok"]

        pill_w = max(124, len(badge_text) * 8 + 34)
        px1 = 182 - pill_w // 2
        px2 = 182 + pill_w // 2
        _draw_rounded_rect(c, px1, 16, px2, 42, 13, fill=b_bg, outline="", width=0)
        c.create_oval(px1 + 12, 26, px1 + 18, 32, fill=dot, outline="")
        c.create_text(
            182 + 5, 29, text=badge_text, fill=b_fg, font=("Segoe UI", 8, "bold")
        )

        cx, cy, r = 182, 136, 72
        x1, y1, x2, y2 = cx - r, cy - r, cx + r, cy + r
        c.create_arc(
            x1, y1, x2, y2, start=225, extent=-270, style=tk.ARC, outline=t["track_ring"], width=13
        )

        color = self._color_for_pct(pct, is_charging)
        if pct is not None and pct > 0:
            sweep = -270.0 * (min(100, max(0, pct)) / 100.0)
            c.create_arc(
                x1, y1, x2, y2, start=225, extent=sweep, style=tk.ARC, outline=color, width=13
            )

        pct_str = "--%" if pct is None else f"{pct}%"
        c.create_text(
            cx, cy - 6, text=pct_str,
            fill=color if pct is not None else t["text_muted"],
            font=("Segoe UI", 32, "bold"),
        )
        c.create_text(
            cx, cy + 28,
            text="Charging" if is_charging else ("On Battery" if pct is not None else ""),
            fill=t["text_secondary"],
            font=("Segoe UI", 9),
        )

        c.create_text(
            182, 240, text=subtext, fill=t["text_secondary"], font=("Segoe UI", 9), width=324
        )

    def _draw_metric_card(self, canvas, title, value, sub):
        t = self.theme
        canvas.delete("all")
        _draw_rounded_rect(
            canvas, 1, 1, 175, 83, 14, fill=t["bg_card"], outline=t["border_card"], width=1
        )
        canvas.create_text(
            16, 20, text=title, anchor="w", fill=t["text_muted"], font=("Segoe UI", 8, "bold")
        )
        canvas.create_text(
            16, 44, text=value, anchor="w", fill=t["text_primary"], font=("Segoe UI", 11, "bold")
        )
        canvas.create_text(
            16, 65, text=sub, anchor="w", fill=t["text_secondary"], font=("Segoe UI", 8)
        )

    def _draw_mini_card(self, pct, is_charging, status_text):
        t = self.theme
        c = self.mini_frame
        c.delete("all")
        _draw_rounded_rect(
            c, 1, 1, 247, 81, 14, fill=t["bg_card"], outline=t["border_card"], width=1
        )
        color = self._color_for_pct(pct, is_charging)
        pct_str = "--%" if pct is None else f"{pct}%"
        c.create_text(
            16, 28, text=pct_str, anchor="w",
            fill=color if pct is not None else t["text_muted"],
            font=("Segoe UI", 20, "bold"),
        )
        c.create_text(
            88, 28, text=status_text, anchor="w", fill=t["text_secondary"], font=("Segoe UI", 9)
        )
        _draw_rounded_rect(
            c, 182, 14, 234, 38, 8, fill=t["bg_card_alt"], outline=t["border_subtle"], width=1
        )
        c.create_text(208, 26, text="Expand", fill=t["text_primary"], font=("Segoe UI", 8, "bold"))

        _draw_rounded_rect(c, 16, 56, 232, 65, 4, fill=t["track_ring"], outline="")
        if pct is not None and pct > 0:
            fw = max(10, int(216 * (pct / 100.0)))
            _draw_rounded_rect(c, 16, 56, 16 + fw, 65, 4, fill=color, outline="")

    def _on_mini_click(self, event):
        if 180 <= event.x <= 236 and 12 <= event.y <= 40:
            self.toggle_mini_mode()

    def _on_open_driver(self):
        if launch_or_focus_driver():
            self.after(1500, self.refresh_battery)

    def _color_for_pct(self, pct, is_charging):
        t = self.theme
        if is_charging:
            return t["color_cyan"]
        if pct is None:
            return t["text_muted"]
        if pct > 45:
            return t["color_green"]
        if pct > 20:
            return t["color_amber"]
        return t["color_red"]

    def toggle_pin(self):
        t = self.theme
        self.always_on_top = not self.always_on_top
        self.wm_attributes("-topmost", self.always_on_top)
        if self.always_on_top:
            self.pin_btn.config_button(
                text="Pinned", bg=t["accent_blue"], hover_bg="#60A5FA", fg="#FFFFFF", border=t["accent_blue"]
            )
        else:
            self.pin_btn.config_button(
                text="Pin", bg=t["bg_card"], hover_bg=t["btn_hover"], fg=t["text_secondary"], border=t["border_subtle"]
            )

    def toggle_alert(self):
        t = self.theme
        self.low_alert_enabled = not self.low_alert_enabled
        if self.low_alert_enabled:
            self.alert_btn.config_button(text="Alert: On", fg=t["text_primary"])
        else:
            self.alert_btn.config_button(text="Alert: Off", fg=t["text_muted"])

    def cycle_interval(self):
        self.interval_idx = (self.interval_idx + 1) % len(self.INTERVAL_OPTIONS)
        label, ms = self.INTERVAL_OPTIONS[self.interval_idx]
        self.refresh_interval_ms = ms
        self.interval_btn.config_button(text=f"Auto: {label}")
        self._schedule_next_refresh()

    def toggle_mini_mode(self):
        self.mini_mode = not self.mini_mode
        if self.mini_mode:
            self.top_frame.pack_forget()
            self.hero_canvas.pack_forget()
            self.driver_btn.pack_forget()
            self.metrics_frame.pack_forget()
            self.bottom_frame.pack_forget()
            self.mini_frame.pack(padx=6, pady=6)
            self.geometry("260x94")
        else:
            self.mini_frame.pack_forget()
            self.top_frame.pack(fill=tk.X)
            self.hero_canvas.pack(padx=20, pady=(0, 12))
            self.metrics_frame.pack(fill=tk.X, pady=(0, 12))
            self.bottom_frame.pack(fill=tk.X, side=tk.BOTTOM)
            self.geometry("404x540")
            if self.last_info:
                self._update_ui_with_info(self.last_info)

    def _schedule_next_refresh(self):
        if self._after_id is not None:
            self.after_cancel(self._after_id)
            self._after_id = None
        if self.refresh_interval_ms > 0:
            self._after_id = self.after(self.refresh_interval_ms, self.refresh_battery)

    def refresh_battery(self):
        if self._is_fetching:
            return
        self._is_fetching = True
        self.refresh_btn.config_button(text="Reading...", disabled=True)
        threading.Thread(target=self._fetch_battery_async, daemon=True).start()

    def _fetch_battery_async(self):
        info = query_mouse_battery()
        self.after(0, lambda: self._update_ui_with_info(info))

    def _update_ui_with_info(self, info):
        self._is_fetching = False
        self.last_info = info
        self.refresh_btn.config_button(text="Refresh", disabled=False)
        now_str = datetime.now().strftime("%H:%M:%S")

        self.driver_btn.pack_forget()

        model = info.get("model") or "Attack Shark Mouse"
        if model == "Attack Shark Mouse":
            subtitle = "Universal Wireless Mouse"
        elif model.lower().startswith("attack shark "):
            subtitle = model[13:]
        else:
            subtitle = model
        self.model_label.config(text=subtitle)

        if not info["connected"]:
            self._draw_hero_gauge(None, False, "DISCONNECTED", info["detail"], "disconnected")
            self._draw_metric_card(self.conn_card, "CONNECTION", "Offline", "No dongle found")
            self._draw_metric_card(self.session_card, "SESSION", "--", f"Updated {now_str}")
            self._draw_mini_card(None, False, "Disconnected")
            return

        pct = info["percentage"]
        is_charging = info["charging"]
        conn_type = info.get("connection_type") or "2.4G Wireless"
        conn_label = conn_type.upper()

        if pct is None:
            src_state = info.get("source")
            badge_text = f"CHARGING ({conn_label})" if is_charging else (
                "WAITING FOR SYNC" if src_state == "waiting_for_event" else conn_label
            )
            if src_state == "waiting_for_event" and self.history:
                last_pct = self.history[-1][1]
                self._draw_hero_gauge(
                    last_pct, is_charging, badge_text,
                    "Cached reading — wake mouse to refresh", "waiting"
                )
                self._draw_metric_card(self.conn_card, "CONNECTION", conn_type, "Cached state")
                self._draw_metric_card(
                    self.session_card, "SESSION", f"Last {last_pct}%", f"Updated {now_str}"
                )
                self._draw_mini_card(last_pct, is_charging, "Last known")
            else:
                self._draw_hero_gauge(None, is_charging, badge_text, info["detail"], "waiting")
                self._draw_metric_card(self.conn_card, "CONNECTION", conn_type, "Waiting for HID")
                self._draw_metric_card(self.session_card, "SESSION", "--", f"Updated {now_str}")
                if not self.mini_mode and is_driver_installed() and src_state in (
                    "waiting_for_event", "driver_not_running", "driver_minimized", "driver_covered"
                ):
                    btn_text = (
                        "Restore Attack Shark Driver"
                        if src_state in ("driver_minimized", "driver_covered")
                        else "Open Attack Shark Driver"
                    )
                    self.driver_btn.config_button(text=btn_text)
                    self.driver_btn.pack(pady=(0, 8))
                self._draw_mini_card(None, is_charging, "Sync Driver")
            return

        src = info.get("source")
        src_tag = (
            "Direct HID Event"
            if src == "hid_event"
            else ("Direct HID" if src == "direct_hid" else "Driver Sync")
        )
        if is_charging:
            badge_text = f"CHARGING ({conn_label})"
            subtext = f"Plugged in / Charging Dock ({src_tag})"
            self._low_alert_triggered = False
        else:
            badge_text = conn_label
            subtext = f"Operating on Battery ({src_tag})"
            if pct <= 20:
                if self.low_alert_enabled and not self._low_alert_triggered:
                    self._low_alert_triggered = True
                    try:
                        winsound.MessageBeep(winsound.MB_ICONEXCLAMATION)
                    except Exception:
                        pass
            else:
                self._low_alert_triggered = False

        self._draw_hero_gauge(pct, is_charging, badge_text, subtext, "ok")
        self._draw_metric_card(self.conn_card, "CONNECTION", conn_type, src_tag)

        if not self.history or self.history[-1][1] != pct:
            self.history.append((now_str, pct))
            if len(self.history) > 20:
                self.history.pop(0)
            self._save_cached_state(now_str, pct)

        if len(self.history) >= 2:
            first_t, first_p = self.history[0]
            delta = pct - first_p
            sign = "+" if delta > 0 else ""
            session_val = f"{first_p}% -> {pct}% ({sign}{delta}%)"
        else:
            session_val = f"Start {pct}% ({self.history[0][0]})"

        self._draw_metric_card(self.session_card, "SESSION", session_val, f"Updated {now_str}")
        self._draw_mini_card(pct, is_charging, "Charging" if is_charging else conn_type)


def main():
    app = MouseBatteryApp()
    app.mainloop()


if __name__ == "__main__":
    main()
