# Attack Shark — Universal Mouse Battery Monitor

A lightweight, native Windows desktop & CLI battery monitor written in **Rust** (Win32 + GDI+) for **Attack Shark wireless gaming mice** — **no official Attack Shark software or Python required**.

- **~512 KB** standalone `.exe`
- **~29 MB** RAM footprint
- **Direct HID hardware reads** with zero background polling by default

---

## Supported Mouse Families
- **Beken / Xenta (`VID 0x1D57`)**: X11SE *(hardware-verified)*, X11, X6, X3, R1, M8 (2.4G dongle & Wired USB)
- **DriverCore (`VID 0x373E`)**: R5 Ultra & compatible models
- **CompX / Areson (`VID 0x3554`, `0x25A7`)**: X3 Pro / Max, R2, R3 & compatible models
- **Auto-Discovery**: Also detects any HID device whose USB product string contains `Attack Shark`.

---

## Features
- **Direct HID Hardware Query**: Queries the mouse directly over Windows HID (`CreateFileW` / `HidD_SetFeature` / `ReadFile`) and closes handles immediately after each read so it never interferes with wireless tracking.
- **System Tray Battery Icon**:
  - Minimizing (`—`) or closing (`X`) hides the window to the Windows system tray.
  - Displays your live battery percentage number in a color-coded tray icon (Green `> 45%`, Amber `21–45%`, Red `≤ 20%`, Cyan when charging).
  - Left-click to restore the window; right-click for **Show Window**, **Refresh Battery**, or **Quit**.
- **Dashboard UI**:
  - **270° Radial Arc Gauge** with connection pill badge and session tracking.
  - **Light & Dark Themes (`T`)**: Clean SaaS-style Light and Dark modes, saved automatically.
  - **Mini Mode (`M`)**: Collapses into a compact `260×94` widget.
  - **Safe Manual-First Refresh**: Defaults to `Auto: Off` with optional `1m` / `5m` auto-refresh.
  - **Low Battery Alert**: Optional audio chime at `≤ 20%`.
  - **Persistent State**: Caches your last reading and theme in `%LOCALAPPDATA%\MouseBatteryMonitor\last_state.json`.
- **CLI & JSON Modes**: Run `MouseBatteryMonitor.exe --cli` or `--json` from a terminal.

---

## Quick Start

1. Go to the [**Releases**](https://github.com/charloslemay-del/attakshark-mouse-battery/releases/latest) page.
2. Download **`MouseBatteryMonitor.exe`**.
3. Double-click **`MouseBatteryMonitor.exe`** to run.

---

## Keyboard Shortcuts
- `F5` or `R`: Refresh battery now
- `T`: Toggle Light / Dark mode
- `M`: Toggle Mini Mode

---

## Build from Source (Rust)
Requires the [Rust toolchain](https://rustup.rs/) on Windows:
```powershell
cargo build --release
```
The compiled executable is output to `target\release\MouseBatteryMonitor.exe`.

---

## HID Protocol Notes
- **Beken (`VID 0x1D57`)**: Sends `0x0C 0x0A 0x01 0xFE 0x01 0xFE` (64-byte Feature Report on `Col04`) while listening on `Col03` (5-byte Interrupt-IN) for `[0x03, 0x07, <pct>, <flag>, 0x0C]`, `[0x03, 0x55|0xE5, 0x40, <state>, <pct>]`, or `0x85 0x60` step events.
- **DriverCore (`VID 0x373E`)**: Reads 65-byte HID Feature Reports (`0x00` / `0x08` / `0x04`).
- **CompX / Areson (`VID 0x3554` / `0x25A7`)**: Uses the 17-byte `GetPower` (`0x08 0x04`) feature request + `0x09` response.

---

## License
[MIT](LICENSE)
