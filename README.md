# Attack Shark X11SE — Mouse Battery Monitor

A lightweight, standalone Windows desktop & CLI battery monitor for the **Attack Shark X11SE** wireless gaming mouse (`VID 0x1D57 / PID 0xFA60` 2.4G dongle and `PID 0x2125` Wired USB) — **no official Attack Shark software required**.

---

## Features
- **Direct HID Hardware Query**: Queries the mouse directly over Windows HID (`kernel32.dll` + `hid.dll`) without needing the official Attack Shark driver installed or running.
- **Safe Manual-First Design**: Defaults to manual refresh (`Auto: Off`) and closes HID handles immediately after each read so it never interferes with wireless mouse tracking. Optional `1m` / `5m` auto-refresh is available.
- **Desktop GUI**:
  - Large percentage display & color-coded progress bar (Green / Yellow / Red / Charging Cyan).
  - **Mini Mode (`M`)**: Collapses into a compact floating widget (`250×92`).
  - **Always on Top (`P`)**: Pin above games or other windows.
  - **Low Battery Alert**: Optional audio chime at `≤ 20%`.
  - **Persistent Last Reading**: Caches your last reading in `%LOCALAPPDATA%\MouseBatteryMonitor\last_state.json`.
- **CLI & JSON Output**: Quick terminal check or JSON output for scripts.

---

## Quick Start

### Option 1: Download Standalone `.exe` (No Python Required)
1. Go to the [**Releases**](https://github.com/charloslemay-del/attakshark-mouse-battery/releases/latest) page.
2. Download **`MouseBatteryMonitor.exe`**.
3. Double-click **`MouseBatteryMonitor.exe`** to run (no Python or Attack Shark software needed).

> *Note: Because the `.exe` is unsigned, Windows SmartScreen may show "Windows protected your PC" on first launch — click **More info → Run anyway**.*

### Option 2: Run from Source (Python)
1. Make sure Python 3 is installed on Windows.
2. *(Optional)* Install Pillow only if you also want the Attack Shark driver window fallback:
   ```bash
   pip install -r requirements.txt
   ```
3. Launch GUI or CLI:
   ```bash
   python mouse_battery.py          # Desktop GUI
   python mouse_battery.py --cli    # Terminal output
   python mouse_battery.py --json   # JSON output
   ```
   Or double-click `Launch Monitor (GUI).bat`, `Launch Monitor (Silent).vbs`, or `Check Battery (CLI).bat`.

### Build Standalone `.exe`
Install PyInstaller (`pip install pyinstaller`) and run **`build_exe.bat`**, or:
```bash
pyinstaller --noconfirm --onefile --windowed --name MouseBatteryMonitor mouse_battery.py
```

---

## Keyboard Shortcuts (GUI)
- `F5` or `R`: Refresh battery now
- `P`: Toggle Always on Top
- `M`: Toggle Mini Mode

---

## HID Protocol Notes
- **Target**: Attack Shark X11SE (`VID_1D57&PID_FA60` 2.4G receiver, `PID_2125` Wired USB)
- **Query**: Sends `0x0C 0x0A 0x01 0xFE 0x01 0xFE` (64-byte Feature Report on `Col04`) while listening on `Col03` (5-byte Interrupt-IN).
- **Response**: `[0x03, 0x07, <percentage>, <status_flag>, 0x0C]` on `Col03`, where byte 2 is the battery percentage (`0–100`).

---

## License
[MIT](LICENSE)
