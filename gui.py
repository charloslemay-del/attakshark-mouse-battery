"""
Modern Desktop GUI for Attack Shark X11SE Mouse Battery Monitor.
"""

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


class MouseBatteryApp(tk.Tk):
    INTERVAL_OPTIONS = [
        ("Off", 0),
        ("1m", 60000),
        ("5m", 300000),
    ]

    def __init__(self):
        super().__init__()

        self.title("Mouse Battery Monitor")
        self.geometry("390x495")
        self.resizable(False, False)
        self.configure(bg="#14181d")

        try:
            self.attributes("-alpha", 0.98)
        except Exception:
            pass

        self.always_on_top = False
        self.mini_mode = False
        self.low_alert_enabled = True
        self._low_alert_triggered = False
        self.interval_idx = 0
        self.refresh_interval_ms = self.INTERVAL_OPTIONS[0][1]

        self._after_id = None
        self._is_fetching = False
        self.history = []  # list of (timestamp_str, pct)
        self.last_info = None
        self._cache_path = os.path.join(
            os.environ.get("LOCALAPPDATA", os.path.expanduser("~")),
            "MouseBatteryMonitor",
            "last_state.json",
        )
        self._load_cached_reading()

        self.protocol("WM_DELETE_WINDOW", self._on_close)

        self._build_ui()
        self._bind_shortcuts()
        self.refresh_battery()

    def _load_cached_reading(self):
        try:
            if os.path.isfile(self._cache_path):
                with open(self._cache_path, "r", encoding="utf-8") as f:
                    data = json.load(f)
                pct = data.get("percentage")
                ts = data.get("timestamp")
                if isinstance(pct, int) and 0 <= pct <= 100 and ts:
                    self.history.append((ts, pct))
        except Exception:
            pass

    def _save_cached_reading(self, ts, pct):
        try:
            os.makedirs(os.path.dirname(self._cache_path), exist_ok=True)
            with open(self._cache_path, "w", encoding="utf-8") as f:
                json.dump({"timestamp": ts, "percentage": pct}, f)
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

    def _build_ui(self):
        # --- Header ---
        self.top_frame = tk.Frame(self, bg="#14181d", padx=20, pady=14)
        self.top_frame.pack(fill=tk.X)

        header_row = tk.Frame(self.top_frame, bg="#14181d")
        header_row.pack(fill=tk.X)

        tk.Label(
            header_row,
            text="ATTACK SHARK",
            font=("Segoe UI", 10, "bold"),
            fg="#FF7A00",
            bg="#14181d",
        ).pack(side=tk.LEFT)

        self.mini_btn = tk.Button(
            header_row,
            text="Mini",
            font=("Segoe UI", 8),
            bg="#21262D",
            fg="#8B949E",
            activebackground="#30363D",
            activeforeground="#FFFFFF",
            relief=tk.FLAT,
            padx=8,
            pady=2,
            cursor="hand2",
            command=self.toggle_mini_mode,
        )
        self.mini_btn.pack(side=tk.RIGHT)

        self.model_label = tk.Label(
            self.top_frame,
            text="Universal Wireless Mouse",
            font=("Segoe UI", 15, "bold"),
            fg="#FFFFFF",
            bg="#14181d",
        )
        self.model_label.pack(anchor="w")

        # --- Main Card ---
        self.card = tk.Frame(
            self,
            bg="#1E232A",
            padx=20,
            pady=20,
            highlightthickness=1,
            highlightbackground="#2D3540",
        )
        self.card.pack(fill=tk.BOTH, expand=True, padx=20, pady=(0, 12))

        self.status_badge = tk.Label(
            self.card,
            text="CHECKING...",
            font=("Segoe UI", 9, "bold"),
            fg="#8B949E",
            bg="#262C36",
            padx=10,
            pady=4,
        )
        self.status_badge.pack(anchor="center", pady=(0, 12))

        self.pct_label = tk.Label(
            self.card,
            text="--%",
            font=("Segoe UI", 44, "bold"),
            fg="#00E676",
            bg="#1E232A",
        )
        self.pct_label.pack(anchor="center")

        self.substatus_label = tk.Label(
            self.card,
            text="Reading device...",
            font=("Segoe UI", 10),
            fg="#A0AAB5",
            bg="#1E232A",
            wraplength=310,
            justify=tk.CENTER,
        )
        self.substatus_label.pack(anchor="center", pady=(4, 14))

        # Progress Bar
        self.canvas_width = 300
        self.canvas_height = 16
        self.bar_canvas = tk.Canvas(
            self.card,
            width=self.canvas_width,
            height=self.canvas_height,
            bg="#161B22",
            highlightthickness=0,
        )
        self.bar_canvas.pack(anchor="center", pady=(0, 12))

        # Driver Action Button (shown only when driver needs to be opened/restored)
        self.driver_btn = tk.Button(
            self.card,
            text="Open Attack Shark Driver",
            font=("Segoe UI", 9, "bold"),
            bg="#2D3540",
            fg="#E6EDF3",
            activebackground="#3B4452",
            activeforeground="#FFFFFF",
            relief=tk.FLAT,
            padx=12,
            pady=5,
            cursor="hand2",
            command=self._on_open_driver,
        )

        # Metadata / History Row inside Card
        self.meta_label = tk.Label(
            self.card,
            text="Last updated: --:--:--",
            font=("Segoe UI", 9),
            fg="#6E7681",
            bg="#1E232A",
        )
        self.meta_label.pack(side=tk.BOTTOM, pady=(6, 0))

        self.history_label = tk.Label(
            self.card,
            text="",
            font=("Segoe UI", 9),
            fg="#8B949E",
            bg="#1E232A",
        )
        self.history_label.pack(side=tk.BOTTOM)

        # --- Bottom Controls ---
        self.bottom_frame = tk.Frame(self, bg="#14181d", padx=20, pady=10)
        self.bottom_frame.pack(fill=tk.X, side=tk.BOTTOM)

        self.refresh_btn = tk.Button(
            self.bottom_frame,
            text="Refresh",
            font=("Segoe UI", 10, "bold"),
            bg="#FF7A00",
            fg="#FFFFFF",
            activebackground="#E06900",
            activeforeground="#FFFFFF",
            relief=tk.FLAT,
            padx=14,
            pady=6,
            cursor="hand2",
            command=self.refresh_battery,
        )
        self.refresh_btn.pack(side=tk.LEFT)

        self.interval_btn = tk.Button(
            self.bottom_frame,
            text="Auto: Off",
            font=("Segoe UI", 9),
            bg="#21262D",
            fg="#C9D1D9",
            activebackground="#30363D",
            activeforeground="#FFFFFF",
            relief=tk.FLAT,
            padx=10,
            pady=6,
            cursor="hand2",
            command=self.cycle_interval,
        )
        self.interval_btn.pack(side=tk.LEFT, padx=(8, 0))

        self.alert_btn = tk.Button(
            self.bottom_frame,
            text="Alert: On",
            font=("Segoe UI", 9),
            bg="#21262D",
            fg="#C9D1D9",
            activebackground="#30363D",
            activeforeground="#FFFFFF",
            relief=tk.FLAT,
            padx=10,
            pady=6,
            cursor="hand2",
            command=self.toggle_alert,
        )
        self.alert_btn.pack(side=tk.LEFT, padx=(8, 0))

        self.pin_btn = tk.Button(
            self.bottom_frame,
            text="Pin",
            font=("Segoe UI", 9),
            bg="#21262D",
            fg="#8B949E",
            activebackground="#30363D",
            activeforeground="#FFFFFF",
            relief=tk.FLAT,
            padx=10,
            pady=6,
            cursor="hand2",
            command=self.toggle_pin,
        )
        self.pin_btn.pack(side=tk.RIGHT)

        # --- Mini Mode Frame (hidden by default) ---
        self.mini_frame = tk.Frame(
            self,
            bg="#1E232A",
            padx=12,
            pady=10,
            highlightthickness=1,
            highlightbackground="#2D3540",
        )
        mini_top = tk.Frame(self.mini_frame, bg="#1E232A")
        mini_top.pack(fill=tk.X)

        self.mini_pct_label = tk.Label(
            mini_top,
            text="--%",
            font=("Segoe UI", 20, "bold"),
            fg="#00E676",
            bg="#1E232A",
        )
        self.mini_pct_label.pack(side=tk.LEFT)

        self.mini_status_label = tk.Label(
            mini_top,
            text="Checking...",
            font=("Segoe UI", 9),
            fg="#A0AAB5",
            bg="#1E232A",
        )
        self.mini_status_label.pack(side=tk.LEFT, padx=(10, 0))

        tk.Button(
            mini_top,
            text="Expand",
            font=("Segoe UI", 8),
            bg="#21262D",
            fg="#C9D1D9",
            relief=tk.FLAT,
            padx=6,
            pady=2,
            cursor="hand2",
            command=self.toggle_mini_mode,
        ).pack(side=tk.RIGHT)

        self.mini_bar = tk.Canvas(
            self.mini_frame,
            width=216,
            height=8,
            bg="#161B22",
            highlightthickness=0,
        )
        self.mini_bar.pack(fill=tk.X, pady=(6, 0))

    def _on_open_driver(self):
        if launch_or_focus_driver():
            self.after(1500, self.refresh_battery)

    def _color_for_pct(self, pct, is_charging):
        if is_charging:
            return "#00D2FF"
        if pct is None:
            return "#8B949E"
        if pct > 45:
            return "#00E676"
        if pct > 20:
            return "#FFD600"
        return "#FF3D00"

    def _draw_bar(self, canvas, width, height, percentage, is_charging):
        canvas.delete("all")
        canvas.create_rectangle(0, 0, width, height, fill="#232931", width=0)
        if percentage is not None and percentage > 0:
            fill_w = max(4, int((percentage / 100.0) * width))
            color = self._color_for_pct(percentage, is_charging)
            canvas.create_rectangle(0, 0, fill_w, height, fill=color, width=0)

    def toggle_pin(self):
        self.always_on_top = not self.always_on_top
        self.wm_attributes("-topmost", self.always_on_top)
        if self.always_on_top:
            self.pin_btn.config(bg="#388BFD", fg="#FFFFFF", text="Pinned")
        else:
            self.pin_btn.config(bg="#21262D", fg="#8B949E", text="Pin")

    def toggle_alert(self):
        self.low_alert_enabled = not self.low_alert_enabled
        if self.low_alert_enabled:
            self.alert_btn.config(text="Alert: On", fg="#C9D1D9")
        else:
            self.alert_btn.config(text="Alert: Off", fg="#6E7681")

    def cycle_interval(self):
        self.interval_idx = (self.interval_idx + 1) % len(self.INTERVAL_OPTIONS)
        label, ms = self.INTERVAL_OPTIONS[self.interval_idx]
        self.refresh_interval_ms = ms
        self.interval_btn.config(text=f"Auto: {label}")
        self._schedule_next_refresh()

    def toggle_mini_mode(self):
        self.mini_mode = not self.mini_mode
        if self.mini_mode:
            self.top_frame.pack_forget()
            self.card.pack_forget()
            self.bottom_frame.pack_forget()
            self.mini_frame.pack(fill=tk.BOTH, expand=True, padx=6, pady=6)
            self.geometry("250x92")
        else:
            self.mini_frame.pack_forget()
            self.top_frame.pack(fill=tk.X)
            self.card.pack(fill=tk.BOTH, expand=True, padx=20, pady=(0, 12))
            self.bottom_frame.pack(fill=tk.X, side=tk.BOTTOM)
            self.geometry("390x495")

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
        self.refresh_btn.config(state=tk.DISABLED, text="Reading...")
        threading.Thread(target=self._fetch_battery_async, daemon=True).start()

    def _fetch_battery_async(self):
        info = query_mouse_battery()
        self.after(0, lambda: self._update_ui_with_info(info))

    def _update_ui_with_info(self, info):
        self._is_fetching = False
        self.last_info = info
        self.refresh_btn.config(state=tk.NORMAL, text="Refresh")
        now_str = datetime.now().strftime("%H:%M:%S")
        self.meta_label.config(text=f"Last updated: {now_str}")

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
            self.status_badge.config(text="DISCONNECTED", fg="#FF5252", bg="#3B1C1C")
            self.pct_label.config(text="--%", fg="#6E7681")
            self.substatus_label.config(text=info["detail"], fg="#8B949E")
            self._draw_bar(self.bar_canvas, self.canvas_width, self.canvas_height, 0, False)

            self.mini_pct_label.config(text="--%", fg="#6E7681")
            self.mini_status_label.config(text="Disconnected", fg="#FF5252")
            self._draw_bar(self.mini_bar, 216, 8, 0, False)
        else:
            pct = info["percentage"]
            is_charging = info["charging"]
            conn_label = (info.get("connection_type") or "2.4G Wireless").upper()

            if pct is None:
                src_state = info.get("source")
                badge_text = f"CHARGING ({conn_label})" if is_charging else (
                    "WAITING FOR SYNC" if src_state == "waiting_for_event" else conn_label
                )
                badge_fg = "#00D2FF" if is_charging else "#FFD600"
                badge_bg = "#102E3C" if is_charging else "#332B10"
                self.status_badge.config(text=badge_text, fg=badge_fg, bg=badge_bg)

                if src_state == "waiting_for_event" and self.history:
                    last_pct = self.history[-1][1]
                    self.pct_label.config(text=f"{last_pct}%", fg="#8B949E")
                    self.substatus_label.config(text="Last known reading (waiting for update)", fg="#8B949E")
                    self._draw_bar(self.bar_canvas, self.canvas_width, self.canvas_height, last_pct, is_charging)
                    self.mini_pct_label.config(text=f"{last_pct}%", fg="#8B949E")
                    self.mini_status_label.config(text="Last known", fg="#FFD600")
                    self._draw_bar(self.mini_bar, 216, 8, last_pct, is_charging)
                else:
                    self.pct_label.config(text="N/A", fg="#8B949E")
                    self.substatus_label.config(text=info["detail"], fg="#C9D1D9")
                    self._draw_bar(self.bar_canvas, self.canvas_width, self.canvas_height, 0, False)
                    if is_driver_installed() and src_state in (
                        "waiting_for_event",
                        "driver_not_running",
                        "driver_minimized",
                        "driver_covered",
                    ):
                        btn_text = (
                            "Restore Attack Shark Driver"
                            if src_state in ("driver_minimized", "driver_covered")
                            else "Open Attack Shark Driver"
                        )
                        self.driver_btn.config(text=btn_text)
                        self.driver_btn.pack(anchor="center", pady=(4, 0))
                    self.mini_pct_label.config(text="N/A", fg="#8B949E")
                    self.mini_status_label.config(text="Sync Driver", fg="#FFD600")
                    self._draw_bar(self.mini_bar, 216, 8, 0, False)
            else:
                color = self._color_for_pct(pct, is_charging)
                src = info.get("source")
                src_tag = (
                    "Direct HID Event"
                    if src == "hid_event"
                    else ("Direct HID" if src == "direct_hid" else "Driver Sync")
                )
                if is_charging:
                    self.status_badge.config(text=f"CHARGING ({conn_label})", fg="#00D2FF", bg="#102E3C")
                    self.substatus_label.config(text=f"Plugged in / Charging Dock ({src_tag})", fg="#79C0FF")
                    self._low_alert_triggered = False
                else:
                    self.status_badge.config(text=conn_label, fg="#00E676", bg="#163828")
                    self.substatus_label.config(text=f"Operating on Battery ({src_tag})", fg="#8B949E")
                    if pct <= 20:
                        if self.low_alert_enabled and not self._low_alert_triggered:
                            self._low_alert_triggered = True
                            try:
                                winsound.MessageBeep(winsound.MB_ICONEXCLAMATION)
                            except Exception:
                                pass
                    else:
                        self._low_alert_triggered = False

                self.pct_label.config(text=f"{pct}%", fg=color)
                self._draw_bar(self.bar_canvas, self.canvas_width, self.canvas_height, pct, is_charging)

                self.mini_pct_label.config(text=f"{pct}%", fg=color)
                self.mini_status_label.config(
                    text="Charging" if is_charging else conn_label.title(),
                    fg="#79C0FF" if is_charging else "#8B949E",
                )
                self._draw_bar(self.mini_bar, 216, 8, pct, is_charging)

                # Record history when percentage changes or on first reading
                if not self.history or self.history[-1][1] != pct:
                    self.history.append((now_str, pct))
                    if len(self.history) > 20:
                        self.history.pop(0)
                    self._save_cached_reading(now_str, pct)

                if len(self.history) >= 2:
                    first_t, first_p = self.history[0]
                    delta = pct - first_p
                    sign = "+" if delta > 0 else ""
                    self.history_label.config(
                        text=f"Session: {first_p}% ({first_t}) -> {pct}% ({sign}{delta}%)"
                    )
                elif len(self.history) == 1:
                    self.history_label.config(text=f"Session start: {pct}% at {self.history[0][0]}")

        self._schedule_next_refresh()


def main():
    app = MouseBatteryApp()
    app.mainloop()


if __name__ == "__main__":
    main()
