"""
Universal Attack Shark Mouse Battery Reader
Reads connection status, charging state, and battery percentage directly
over Windows HID across Attack Shark mouse families (Beken 0x1D57,
DriverCore 0x373E, CompX/Areson 0x3554/0x25A7), with optional Attack Shark
driver window fallback.
"""

import ctypes
from ctypes import wintypes
import os
import threading
import time
import winreg

try:
    from PIL import Image
    HAS_PIL = True
except ImportError:
    HAS_PIL = False

kernel32 = ctypes.windll.kernel32
user32 = ctypes.windll.user32
gdi32 = ctypes.windll.gdi32
hid = ctypes.windll.hid
shell32 = ctypes.windll.shell32

GENERIC_READ = 0x80000000
GENERIC_WRITE = 0x40000000
FILE_SHARE_READ = 1
FILE_SHARE_WRITE = 2
OPEN_EXISTING = 3
FILE_FLAG_OVERLAPPED = 0x40000000

HID_DEVICE_CLASS_GUID = "{4d1e55b2-f16f-11cf-88cb-001111000030}"

# Known Attack Shark USB Vendor IDs and wired PIDs
BEKEN_VID = 0x1D57
DRIVERCORE_VID = 0x373E
COMPX_VIDS = (0x3554, 0x25A7)
KNOWN_VIDS = (BEKEN_VID, DRIVERCORE_VID) + COMPX_VIDS

# Known wired PIDs across Attack Shark models (X11SE, X11, X3, X6, R1, etc.)
KNOWN_WIRED_PIDS = {
    0x2125,  # X11SE Wired
    0xFA55,  # X11 / X3 / X6 Wired
    0xFA57,  # X3/X6 Wired alt
    0xFA65,  # X11SE Wired alt
}

# Friendly names for generic dongle strings
GENERIC_DONGLE_NAMES = {
    "",
    "2.4g wireless device",
    "wireless gaming mouse",
    "gaming mouse",
    "usb receiver",
}

DEFAULT_DEVICE_NAME = "Attack Shark Mouse"
DRIVER_EXE_PATH = r"C:\Program Files (x86)\Attack Shark Software\AttackShark.exe"
MAX_GAUGE_WIDTH = 87.0


class _OVERLAPPED(ctypes.Structure):
    _fields_ = [
        ("Internal", ctypes.c_ulonglong),
        ("InternalHigh", ctypes.c_ulonglong),
        ("Offset", wintypes.DWORD),
        ("OffsetHigh", wintypes.DWORD),
        ("hEvent", wintypes.HANDLE),
    ]


class _HIDD_ATTRIBUTES(ctypes.Structure):
    _fields_ = [
        ("Size", wintypes.ULONG),
        ("VendorID", wintypes.USHORT),
        ("ProductID", wintypes.USHORT),
        ("VersionNumber", wintypes.USHORT),
    ]


class _BITMAPINFOHEADER(ctypes.Structure):
    _fields_ = [
        ("biSize", wintypes.DWORD),
        ("biWidth", wintypes.LONG),
        ("biHeight", wintypes.LONG),
        ("biPlanes", wintypes.WORD),
        ("biBitCount", wintypes.WORD),
        ("biCompression", wintypes.DWORD),
        ("biSizeImage", wintypes.DWORD),
        ("biXPelsPerMeter", wintypes.LONG),
        ("biYPelsPerMeter", wintypes.LONG),
        ("biClrUsed", wintypes.DWORD),
        ("biClrImportant", wintypes.DWORD),
    ]


def _open_hid_handle(path, access, overlapped=False):
    flags = FILE_FLAG_OVERLAPPED if overlapped else 0
    h = kernel32.CreateFileW(
        path,
        access,
        FILE_SHARE_READ | FILE_SHARE_WRITE,
        None,
        OPEN_EXISTING,
        flags,
        None,
    )
    if h == -1 or h == 0:
        return None
    return h


def _get_hid_info(handle):
    """Returns (vid, pid, product_string) for an open HID handle."""
    attr = _HIDD_ATTRIBUTES(ctypes.sizeof(_HIDD_ATTRIBUTES))
    vid, pid = 0, 0
    if hid.HidD_GetAttributes(handle, ctypes.byref(attr)):
        vid = attr.VendorID
        pid = attr.ProductID
    buf = ctypes.create_unicode_buffer(128)
    name = ""
    if hid.HidD_GetProductString(handle, buf, 256):
        name = buf.value.strip()
    return vid, pid, name


def _format_model_name(vid, pid, raw_name):
    """Builds a clean display name from the USB product string and VID/PID."""
    clean = (raw_name or "").strip()
    if clean.lower() not in GENERIC_DONGLE_NAMES:
        if "attack" not in clean.lower():
            return f"Attack Shark {clean}"
        return clean
    if vid == DRIVERCORE_VID:
        return "Attack Shark (DriverCore)"
    if vid in COMPX_VIDS:
        return "Attack Shark (CompX)"
    return DEFAULT_DEVICE_NAME


def _infer_connection_type(pid, raw_name):
    if pid in KNOWN_WIRED_PIDS or "wired" in (raw_name or "").lower():
        return "Wired USB"
    return "2.4G Wireless"


def _enumerate_hid_paths():
    """Yields all HID device interface paths from the Windows DeviceClasses key."""
    try:
        base_key = winreg.OpenKey(
            winreg.HKEY_LOCAL_MACHINE,
            f"SYSTEM\\CurrentControlSet\\Control\\DeviceClasses\\{HID_DEVICE_CLASS_GUID}",
        )
    except Exception:
        return

    try:
        num_subkeys = winreg.QueryInfoKey(base_key)[0]
        for i in range(num_subkeys):
            sub_name = winreg.EnumKey(base_key, i)
            yield sub_name, sub_name.replace("##?#", "\\\\?\\")
    finally:
        base_key.Close()


def find_attack_shark_devices():
    """
    Scans Windows HID interfaces for any connected Attack Shark mouse
    (Beken 0x1D57, DriverCore 0x373E, CompX/Areson 0x3554/0x25A7, or
    any device whose USB product string contains 'Attack Shark').
    Returns a list of device dicts sorted with Wired USB first, then 2.4G.
    """
    found = []
    for sub_name, path in _enumerate_hid_paths():
        sub_lower = sub_name.lower()
        is_known_vid = any(f"vid_{v:04x}" in sub_lower for v in KNOWN_VIDS)
        # Only probe vendor collections or named devices to avoid unrelated peripherals
        if not is_known_vid and "col" not in sub_lower:
            continue

        is_col03 = "col03" in sub_lower
        access = GENERIC_READ if is_col03 else (GENERIC_READ | GENERIC_WRITE)
        h = _open_hid_handle(path, access)
        if not h and access != GENERIC_READ:
            h = _open_hid_handle(path, GENERIC_READ)
        if not h:
            continue

        try:
            vid, pid, raw_name = _get_hid_info(h)
        finally:
            kernel32.CloseHandle(h)

        is_named_as = "attack shark" in raw_name.lower() or "attackshark" in raw_name.lower()
        if vid not in KNOWN_VIDS and not is_named_as:
            continue

        family = "generic"
        if vid == BEKEN_VID:
            family = "beken"
        elif vid == DRIVERCORE_VID:
            family = "drivercore"
        elif vid in COMPX_VIDS:
            family = "compx"

        conn_type = _infer_connection_type(pid, raw_name)
        found.append(
            {
                "path": path,
                "sub_lower": sub_lower,
                "vid": vid,
                "pid": pid,
                "family": family,
                "raw_name": raw_name,
                "model": _format_model_name(vid, pid, raw_name),
                "connection_type": conn_type,
            }
        )

    # Prefer Wired USB over 2.4G Wireless, and Col04 over other interfaces
    found.sort(
        key=lambda d: (
            0 if d["connection_type"] == "Wired USB" else 1,
            0 if "col04" in d["sub_lower"] else (1 if "col03" in d["sub_lower"] else 2),
        )
    )
    return found


def find_mouse_hid_path(col="col04"):
    """
    Backward-compatible helper to locate a specific HID collection (e.g. col04 or col03)
    for a connected Attack Shark mouse. Returns (path, connection_type) or (None, None).
    """
    col_lower = col.lower()
    for dev in find_attack_shark_devices():
        if col_lower in dev["sub_lower"]:
            return dev["path"], dev["connection_type"]
    return None, None


def switch_to_default_desktop():
    """Switches thread desktop to Default so background tasks can inspect GUI windows."""
    hdesk = user32.OpenDesktopW("Default", 0, False, 0x01FF)
    if hdesk:
        user32.SetThreadDesktop(hdesk)
        user32.CloseDesktop(hdesk)
        return True
    return False


def find_attack_shark_window():
    """Finds the HWND of the running Attack Shark software window."""
    switch_to_default_desktop()
    found_hwnd = [0]

    WNDENUMPROC = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)

    def enum_cb(hwnd, lparam):
        cname = ctypes.create_unicode_buffer(256)
        user32.GetClassNameW(hwnd, cname, 256)
        if cname.value == "Attack Shark Software":
            found_hwnd[0] = hwnd
            return False
        return True

    user32.EnumWindows(WNDENUMPROC(enum_cb), 0)
    return found_hwnd[0]


def is_driver_installed():
    """Returns True if the official Attack Shark driver executable exists."""
    return os.path.isfile(DRIVER_EXE_PATH)


def launch_or_focus_driver():
    """
    Launches AttackShark.exe or restores/focuses its window if already running.
    Returns True if launched or focused.
    """
    hwnd = find_attack_shark_window()
    if hwnd:
        switch_to_default_desktop()
        if user32.IsIconic(hwnd):
            user32.ShowWindow(hwnd, 9)  # SW_RESTORE
        else:
            user32.ShowWindow(hwnd, 5)  # SW_SHOW
        user32.SetForegroundWindow(hwnd)
        return True

    if is_driver_installed():
        res = shell32.ShellExecuteW(
            None,
            "open",
            DRIVER_EXE_PATH,
            None,
            os.path.dirname(DRIVER_EXE_PATH),
            1,
        )
        return res > 32
    return False


def read_battery_from_driver():
    """
    Reads the battery gauge rendered by the Attack Shark driver window.
    Returns (percentage, source_code), where percentage is int 0..100 or None.
    """
    if not HAS_PIL:
        return None, "pil_missing"

    hwnd = find_attack_shark_window()
    if not hwnd:
        return None, "driver_not_running"

    switch_to_default_desktop()

    if not user32.IsWindowVisible(hwnd) or user32.IsIconic(hwnd):
        return None, "driver_minimized"

    rect = wintypes.RECT()
    user32.GetWindowRect(hwnd, ctypes.byref(rect))
    w = rect.right - rect.left
    h = rect.bottom - rect.top
    if w <= 260 or h <= 320:
        return None, "driver_minimized"

    hdc_screen = user32.GetDC(0)
    hdc_mem = gdi32.CreateCompatibleDC(hdc_screen)
    hbm = gdi32.CreateCompatibleBitmap(hdc_screen, w, h)
    gdi32.SelectObject(hdc_mem, hbm)

    gdi32.BitBlt(hdc_mem, 0, 0, w, h, hdc_screen, rect.left, rect.top, 0x00CC0020)

    bmi = _BITMAPINFOHEADER()
    bmi.biSize = ctypes.sizeof(_BITMAPINFOHEADER)
    bmi.biWidth = w
    bmi.biHeight = -h
    bmi.biPlanes = 1
    bmi.biBitCount = 32

    buf = (ctypes.c_ubyte * (w * h * 4))()
    gdi32.GetDIBits(hdc_mem, hbm, 0, h, ctypes.byref(buf), ctypes.byref(bmi), 0)

    gdi32.DeleteObject(hbm)
    gdi32.DeleteDC(hdc_mem)
    user32.ReleaseDC(0, hdc_screen)

    try:
        img = Image.frombuffer("RGBA", (w, h), bytes(buf), "raw", "BGRA", 0, 1)

        search_x1 = 20
        search_x2 = min(280, w)
        white_rows = []
        for y in range(h):
            xs = []
            for x in range(search_x1, search_x2):
                r, g, b, _ = img.getpixel((x, y))
                if r > 240 and g > 240 and b > 240:
                    xs.append(x)
            if len(xs) >= 70:
                white_rows.append((y, min(xs), max(xs)))

        if not white_rows:
            return None, "driver_covered"

        top_y = white_rows[0][0]
        bot_y = None
        for r_y, _, _ in reversed(white_rows):
            if 44 <= (r_y - top_y) <= 56:
                bot_y = r_y
                break

        if bot_y is None:
            return None, "driver_covered"

        shell_rows = [r for r in white_rows if top_y <= r[0] <= bot_y]
        shell_x1 = min(r[1] for r in shell_rows)
        shell_x2 = max(r[2] for r in shell_rows)

        fill_xs = []
        for x in range(shell_x1 + 4, max(shell_x1 + 5, shell_x2 - 8)):
            for y in range(top_y + 4, max(top_y + 5, bot_y - 3)):
                r, g, b, _ = img.getpixel((x, y))
                if (max(r, g, b) - min(r, g, b)) > 100 and (r > 180 or g > 180) and b < 80:
                    fill_xs.append(x)

        if not fill_xs:
            return 0, "driver_gauge"

        bar_w = max(fill_xs) - min(fill_xs) + 1
        pct = min(100, max(0, int(round((bar_w / MAX_GAUGE_WIDTH) * 100))))
        return pct, "driver_gauge"
    except Exception:
        return None, "driver_read_error"


def _parse_beken_input_packet(pkt):
    """
    Parses Beken/Xenta Col03 5-byte battery packets across Attack Shark models
    (X11SE, X11, X6, X3, R1). Returns (is_charging, pct_or_None).
    """
    if len(pkt) < 5:
        return False, None

    # X11SE / newer X11: [0x03, 0x07, pct, flag, 0x0C]
    if pkt[0] == 0x03 and pkt[1] == 0x07 and pkt[4] == 0x0C:
        return (pkt[3] != 0), min(100, max(0, pkt[2]))

    # X3 / X6 / X11 / R1: [0x03, 0x55|0xE5, 0x40, state, pct]
    if pkt[0] == 0x03 and pkt[1] in (0x55, 0xE5) and pkt[2] == 0x40:
        return (pkt[3] == 0x03), min(100, max(0, pkt[4]))

    # 10%-step event: [0x85, 0x60, step(1..10), 0x00]
    start = 0 if pkt[0] == 0x85 else (1 if pkt[1] == 0x85 else -1)
    if start != -1 and len(pkt) >= start + 4:
        cmd = pkt[start + 1]
        val = (pkt[start + 3] << 8) | pkt[start + 2]
        if cmd == 0x60 and 1 <= val <= 10:
            return False, val * 10

    return False, None


def _read_single_input_report(path, report_len=5, timeout_ms=400):
    """Reads one overlapped input report from an HID interface and closes immediately."""
    h = _open_hid_handle(path, GENERIC_READ, overlapped=True)
    if not h:
        return None
    h_event = kernel32.CreateEventW(None, True, False, None)
    try:
        ov = _OVERLAPPED()
        ov.hEvent = h_event
        buf = (ctypes.c_ubyte * report_len)()
        rb = wintypes.DWORD(0)
        ok = kernel32.ReadFile(h, ctypes.byref(buf), report_len, ctypes.byref(rb), ctypes.byref(ov))
        if ok:
            return bytes(buf[: rb.value])
        if kernel32.GetLastError() == 997:
            if kernel32.WaitForSingleObject(h_event, timeout_ms) == 0:
                if kernel32.GetOverlappedResult(h, ctypes.byref(ov), ctypes.byref(rb), False):
                    return bytes(buf[: rb.value])
            else:
                kernel32.CancelIo(h)
    finally:
        if h_event:
            kernel32.CloseHandle(h_event)
        kernel32.CloseHandle(h)
    return None


def _query_beken_hid(col4_path, col3_path):
    """
    Queries a Beken-based Attack Shark mouse (VID 0x1D57) via Col04 SetFeature
    (0x0C 0x0A 0x01 0xFE 0x01 0xFE) while listening on Col03.
    """
    h3 = None
    h_event = None
    ov = None
    buf3 = None
    rb = wintypes.DWORD(0)
    read_pending = False

    if col3_path:
        h3 = _open_hid_handle(col3_path, GENERIC_READ, overlapped=True)
        if h3:
            h_event = kernel32.CreateEventW(None, True, False, None)
            ov = _OVERLAPPED()
            ov.hEvent = h_event
            buf3 = (ctypes.c_ubyte * 5)()
            ok_r = kernel32.ReadFile(
                h3, ctypes.byref(buf3), 5, ctypes.byref(rb), ctypes.byref(ov)
            )
            if ok_r or kernel32.GetLastError() == 997:
                read_pending = True

    h4 = _open_hid_handle(col4_path, GENERIC_READ | GENERIC_WRITE)
    if not h4:
        if h3:
            if read_pending:
                kernel32.CancelIo(h3)
            if h_event:
                kernel32.CloseHandle(h_event)
            kernel32.CloseHandle(h3)
        return False, None

    is_charging = False
    pct = None
    try:
        send_buf = (ctypes.c_ubyte * 64)(0x0C, 0x0A, 0x01, 0xFE, 0x01, 0xFE)
        if hid.HidD_SetFeature(h4, ctypes.byref(send_buf), 64):
            if read_pending and h_event:
                if kernel32.WaitForSingleObject(h_event, 400) == 0:
                    if kernel32.GetOverlappedResult(
                        h3, ctypes.byref(ov), ctypes.byref(rb), False
                    ) and rb.value >= 5:
                        is_charging, pct = _parse_beken_input_packet(bytes(buf3))
                else:
                    kernel32.CancelIo(h3)

            if pct is None:
                time.sleep(0.03)
                recv_buf = (ctypes.c_ubyte * 64)()
                recv_buf[0] = 0x0C
                if hid.HidD_GetFeature(h4, ctypes.byref(recv_buf), 64):
                    data = bytes(recv_buf)
                    if data[49] == 0x02:
                        is_charging = True
    finally:
        kernel32.CloseHandle(h4)
        if h3:
            if h_event:
                kernel32.CloseHandle(h_event)
            kernel32.CloseHandle(h3)

    return is_charging, pct


def _query_drivercore_hid(devices):
    """
    Safely queries DriverCore/Lamzu-style Attack Shark mice (VID 0x373E, e.g. R5 Ultra)
    using read-only HidD_GetFeature on Report ID 0x00 (65 bytes).
    """
    for dev in devices:
        h = _open_hid_handle(dev["path"], GENERIC_READ | GENERIC_WRITE) or _open_hid_handle(
            dev["path"], GENERIC_READ
        )
        if not h:
            continue
        try:
            for report_id in (0x00, 0x08, 0x04):
                buf = (ctypes.c_ubyte * 65)()
                buf[0] = report_id
                if hid.HidD_GetFeature(h, ctypes.byref(buf), 65):
                    data = bytes(buf)
                    # Typical layout: [report_id, cmd/status, pct, charging_flag, ...]
                    if 1 <= data[2] <= 100 and data[3] in (0, 1, 2, 3):
                        return (data[3] != 0), data[2]
        finally:
            kernel32.CloseHandle(h)
    return False, None


def _query_compx_hid(devices):
    """
    Queries CompX / Areson Attack Shark mice (VID 0x3554 / 0x25A7, e.g. X3 Pro, R2)
    using the read-only GetPower feature request (0x08 0x04 ... checksum).
    """
    for dev in devices:
        h = _open_hid_handle(dev["path"], GENERIC_READ | GENERIC_WRITE)
        if not h:
            continue
        try:
            req = (ctypes.c_ubyte * 17)()
            req[0] = 0x08
            req[1] = 0x04
            req[16] = (0x55 - sum(req[:16])) & 0xFF
            if hid.HidD_SetFeature(h, ctypes.byref(req), 17):
                time.sleep(0.03)
                resp = (ctypes.c_ubyte * 17)()
                resp[0] = 0x09
                if hid.HidD_GetFeature(h, ctypes.byref(resp), 17) and resp[1] == 0x04:
                    raw_lvl = resp[6]
                    pct = raw_lvl * 10 if 1 <= raw_lvl <= 10 else min(100, raw_lvl)
                    if 0 < pct <= 100:
                        return (resp[7] != 0), pct
        finally:
            kernel32.CloseHandle(h)
    return False, None


def query_hid_status(device_path):
    """Backward-compatible wrapper for Beken Col04 direct query."""
    col3_path, _ = find_mouse_hid_path("col03")
    return _query_beken_hid(device_path, col3_path)


class Col03BatteryListener:
    """
    Optional listener for Attack Shark Col03 HID input events.
    """

    def __init__(self, on_update=None):
        self.on_update = on_update
        self.last_step_pct = None
        self.last_charging = None
        self.last_event_time = None
        self._stop_event = threading.Event()
        self._thread = None
        self._lock = threading.Lock()

    def start(self):
        if self._thread and self._thread.is_alive():
            return
        self._stop_event.clear()
        self._thread = threading.Thread(target=self._run, daemon=True)
        self._thread.start()

    def stop(self):
        self._stop_event.set()

    def get_latest(self):
        with self._lock:
            return self.last_step_pct, self.last_charging, self.last_event_time

    def _parse_packet(self, raw_bytes):
        ev_charging, pct = _parse_beken_input_packet(raw_bytes)
        if pct is None:
            return
        with self._lock:
            self.last_step_pct = pct
            if ev_charging:
                self.last_charging = True
            self.last_event_time = time.time()
        if self.on_update:
            try:
                self.on_update()
            except Exception:
                pass

    def _run(self):
        while not self._stop_event.is_set():
            path, _ = find_mouse_hid_path("col03")
            if not path:
                self._stop_event.wait(2.0)
                continue

            h = _open_hid_handle(path, GENERIC_READ, overlapped=True)
            if not h:
                self._stop_event.wait(2.0)
                continue

            h_event = kernel32.CreateEventW(None, True, False, None)
            try:
                while not self._stop_event.is_set():
                    kernel32.ResetEvent(h_event)
                    ov = _OVERLAPPED()
                    ov.hEvent = h_event
                    buf = (ctypes.c_ubyte * 5)()
                    read_bytes = wintypes.DWORD(0)
                    ok = kernel32.ReadFile(
                        h, ctypes.byref(buf), 5, ctypes.byref(read_bytes), ctypes.byref(ov)
                    )
                    if not ok:
                        err = kernel32.GetLastError()
                        if err != 997:
                            break
                        while not self._stop_event.is_set():
                            w = kernel32.WaitForSingleObject(h_event, 500)
                            if w == 0:
                                if kernel32.GetOverlappedResult(
                                    h, ctypes.byref(ov), ctypes.byref(read_bytes), False
                                ) and read_bytes.value >= 4:
                                    self._parse_packet(bytes(buf))
                                break
                            elif w != 258:
                                kernel32.CancelIo(h)
                                break
                        else:
                            kernel32.CancelIo(h)
                            break
                    elif read_bytes.value >= 4:
                        self._parse_packet(bytes(buf))
            finally:
                kernel32.CloseHandle(h_event)
                kernel32.CloseHandle(h)


_DEFAULT_LISTENER = None


def get_col03_listener(on_update=None):
    global _DEFAULT_LISTENER
    if _DEFAULT_LISTENER is None:
        _DEFAULT_LISTENER = Col03BatteryListener(on_update=on_update)
    elif on_update is not None:
        _DEFAULT_LISTENER.on_update = on_update
    return _DEFAULT_LISTENER


def query_mouse_battery(listener=None):
    """
    Queries mouse connection status, battery percentage, and charging state
    across supported Attack Shark mouse families.
    """
    devices = find_attack_shark_devices()
    if not devices:
        return {
            "success": False,
            "connected": False,
            "model": DEFAULT_DEVICE_NAME,
            "connection_type": None,
            "percentage": None,
            "charging": False,
            "source": "disconnected",
            "status": "Disconnected",
            "detail": "No Attack Shark mouse/dongle detected.",
        }

    primary = devices[0]
    model_name = primary["model"]
    conn_type = primary["connection_type"]
    family = primary["family"]

    hid_charging = False
    direct_pct = None

    if family == "beken":
        col4 = next((d["path"] for d in devices if d["family"] == "beken" and "col04" in d["sub_lower"]), None)
        col3 = next((d["path"] for d in devices if d["family"] == "beken" and "col03" in d["sub_lower"]), None)
        if col4:
            hid_charging, direct_pct = _query_beken_hid(col4, col3)
        elif col3:
            pkt = _read_single_input_report(col3, report_len=5, timeout_ms=400)
            if pkt:
                hid_charging, direct_pct = _parse_beken_input_packet(pkt)
    elif family == "drivercore":
        dc_devs = [d for d in devices if d["family"] == "drivercore"]
        hid_charging, direct_pct = _query_drivercore_hid(dc_devs)
    elif family == "compx":
        cx_devs = [d for d in devices if d["family"] == "compx"]
        hid_charging, direct_pct = _query_compx_hid(cx_devs)

    is_charging = (conn_type == "Wired USB") or hid_charging

    if direct_pct is not None:
        return {
            "success": True,
            "connected": True,
            "model": model_name,
            "connection_type": conn_type,
            "percentage": direct_pct,
            "charging": is_charging,
            "source": "direct_hid",
            "status": "Charging" if is_charging else "On Battery",
            "detail": "Direct HID hardware reading",
        }

    active_listener = listener or _DEFAULT_LISTENER
    if active_listener is not None:
        step_pct, ev_charging, _ = active_listener.get_latest()
        if ev_charging is not None and conn_type != "Wired USB":
            is_charging = is_charging or ev_charging
        if step_pct is not None:
            return {
                "success": True,
                "connected": True,
                "model": model_name,
                "connection_type": conn_type,
                "percentage": step_pct,
                "charging": is_charging,
                "source": "hid_event",
                "status": "Charging" if is_charging else "On Battery",
                "detail": "Direct HID event",
            }

    # Fallback to live driver gauge if Attack Shark Software is open & visible
    pct, source = read_battery_from_driver()
    if pct is not None:
        return {
            "success": True,
            "connected": True,
            "model": model_name,
            "connection_type": conn_type,
            "percentage": pct,
            "charging": is_charging,
            "source": source,
            "status": "Charging" if is_charging else "On Battery",
            "detail": "Live reading from Attack Shark driver",
        }

    return {
        "success": True,
        "connected": True,
        "model": model_name,
        "connection_type": conn_type,
        "percentage": None,
        "charging": is_charging,
        "source": "waiting_for_event",
        "status": "Charging" if is_charging else "Connected",
        "detail": "Connected — wake mouse or open Attack Shark Driver to sync.",
    }


if __name__ == "__main__":
    print("Result:", query_mouse_battery())
