# Attack Shark — Universal Mouse Battery Monitor

A lightweight, standalone Windows desktop & CLI battery monitor for **Attack Shark wireless gaming mice** — **no official Attack Shark software or Python required**.

### Supported Mouse Families
- **Beken / Xenta (`VID 0x1D57`)**: X11SE *(hardware-verified)*, X11, X6, X3, R1, M8 (2.4G dongle & Wired USB)
- **DriverCore (`VID 0x373E`)**: R5 Ultra & compatible models
- **CompX / Areson (`VID 0x3554`, `0x25A7`)**: X3 Pro / Max, R2, R3 & compatible models
- **Auto-Discovery**: Also detects any HID device whose USB product string contains `Attack Shark`.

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
   
---

## Keyboard Shortcuts (GUI)
- `F5` or `R`: Refresh battery now
- `P`: Toggle Always on Top
- `M`: Toggle Mini Mode

---

## HID Protocol Notes
- **Beken (`VID 0x1D57`)**: Sends `0x0C 0x0A 0x01 0xFE 0x01 0xFE` (64-byte Feature Report on `Col04`) while listening on `Col03` (5-byte Interrupt-IN) for `[0x03, 0x07, <pct>, <flag>, 0x0C]`, `[0x03, 0x55|0xE5, 0x40, <state>, <pct>]`, or `0x85 0x60` step events.
- **DriverCore (`VID 0x373E`)**: Reads 65-byte HID Feature Reports (`0x00` / `0x08` / `0x04`).
- **CompX / Areson (`VID 0x3554` / `0x25A7`)**: Uses the 17-byte `GetPower` (`0x08 0x04`) feature request + `0x09` response.

---

## License
[MIT](LICENSE)
