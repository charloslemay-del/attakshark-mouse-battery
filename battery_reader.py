"""
Attack Shark X11SE Mouse Battery Reader
Reads connection status, charging state, and battery gauge percentage
from the mouse HID interface and Attack Shark driver software.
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

TARGET_VID = 0x1D57
TARGET_PID_WIRELESS = 0xFA60
TARGET_PID_WIRED = 0x2125
TARGET_PID_WIRED_ALT = 0xFA65
DEVICE_NAME = "Attack Shark X11SE"
DRIVER_EXE_PATH = r"C:\Program Files (x86)\Attack Shark Software\AttackShark.exe"
MAX_GAUGE_WIDTH = 87.0
FILE_FLAG_OVERLAPPED = 0x40000000


class _OVERLAPPED(ctypes.Structure):
    _fields_ = [
        ("Internal", ctypes.c_ulonglong),
        ("InternalHigh", ctypes.c_ulonglong),
        ("Offset", wintypes.DWORD),
        ("OffsetHigh", wintypes.DWORD),
        ("hEvent", wintypes.HANDLE),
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


def find_mouse_hid_path(col="col04"):
    """
    Dynamically locates a vendor HID interface (e.g. col04 or col03) for the
    Attack Shark X11SE (2.4G wireless dongle or wired USB).
    Returns (path, connection_type) or (None, None).
    """
    guid = "{4d1e55b2-f16f-11cf-88cb-001111000030}"
    try:
        base_key = winreg.OpenKey(
            winreg.HKEY_LOCAL_MACHINE,
            f"SYSTEM\\CurrentControlSet\\Control\\DeviceClasses\\{guid}",
        )
    except Exception:
        return None, None

    targets = [
        (f"vid_{TARGET_VID:04x}&pid_{TARGET_PID_WIRED:04x}", "Wired USB"),
        (f"vid_{TARGET_VID:04x}&pid_{TARGET_PID_WIRED_ALT:04x}", "Wired USB"),
        (f"vid_{TARGET_VID:04x}&pid_{TARGET_PID_WIRELESS:04x}", "2.4G Wireless"),
    ]

    access = GENERIC_READ if col.lower() == "col03" else (GENERIC_READ | GENERIC_WRITE)

    try:
        num_subkeys = winreg.QueryInfoKey(base_key)[0]
        for target_id, conn_type in targets:
            for i in range(num_subkeys):
                sub_name = winreg.EnumKey(base_key, i)
                sub_lower = sub_name.lower()
                if target_id in sub_lower and col.lower() in sub_lower:
                    path = sub_name.replace("##?#", "\\\\?\\")
                    h = kernel32.CreateFileW(
                        path,
                        access,
                        FILE_SHARE_READ | FILE_SHARE_WRITE,
                        None,
                        OPEN_EXISTING,
                        0,
                        None,
                    )
                    if h != -1 and h != 0:
                        kernel32.CloseHandle(h)
                        return path, conn_type
    finally:
        base_key.Close()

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

        # Dynamically locate the white 108x52 battery shell (power_1.png)
        # anywhere in the left sidebar (handles collapsed/expanded panels).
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

        # Find top and bottom horizontal borders of the ~52px-tall battery shell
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

        # Measure gradient fill strictly inside the battery shell interior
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


def query_hid_status(device_path):
    """
    Queries the mouse directly via Col04 SetFeature (0x0C 0x0A 0x01 0xFE 0x01 0xFE)
    while listening on Col03 for the immediate [3, 7, pct, flag, 12] response.
    Returns (is_charging, percentage_or_None).
    """
    col3_path, _ = find_mouse_hid_path("col03")
    h3 = -1
    h_event = None
    ov = None
    buf3 = None
    rb = wintypes.DWORD(0)
    read_pending = False

    if col3_path:
        h3 = kernel32.CreateFileW(
            col3_path,
            GENERIC_READ,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_OVERLAPPED,
            None,
        )
        if h3 != -1 and h3 != 0:
            h_event = kernel32.CreateEventW(None, True, False, None)
            ov = _OVERLAPPED()
            ov.hEvent = h_event
            buf3 = (ctypes.c_ubyte * 5)()
            ok_r = kernel32.ReadFile(
                h3, ctypes.byref(buf3), 5, ctypes.byref(rb), ctypes.byref(ov)
            )
            if ok_r or kernel32.GetLastError() == 997:
                read_pending = True

    h4 = kernel32.CreateFileW(
        device_path,
        GENERIC_READ | GENERIC_WRITE,
        FILE_SHARE_READ | FILE_SHARE_WRITE,
        None,
        OPEN_EXISTING,
        0,
        None,
    )
    if h4 == -1 or h4 == 0:
        if h3 != -1 and h3 != 0:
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
                        pkt = bytes(buf3)
                        if pkt[0] == 0x03 and pkt[1] == 0x07 and pkt[4] == 0x0C:
                            pct = min(100, max(0, pkt[2]))
                            if pkt[3] != 0:
                                is_charging = True
                        elif pkt[0] == 0x03 and pkt[1] == 0x55 and pkt[2] == 0x40:
                            pct = min(100, max(0, pkt[4]))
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
        if h3 != -1 and h3 != 0:
            if h_event:
                kernel32.CloseHandle(h_event)
            kernel32.CloseHandle(h3)

    return is_charging, pct


class Col03BatteryListener:
    """
    Background listener for Attack Shark Col03 HID input events (0x85 0x60 battery
    steps 1..10 -> 10%..100%, and 0x85 0x50 charging/cable flag).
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
        if len(raw_bytes) >= 5 and raw_bytes[0] == 0x03 and raw_bytes[1] == 0x07 and raw_bytes[4] == 0x0C:
            changed = False
            with self._lock:
                self.last_step_pct = min(100, max(0, raw_bytes[2]))
                if raw_bytes[3] != 0:
                    self.last_charging = True
                self.last_event_time = time.time()
                changed = True
            if changed and self.on_update:
                try:
                    self.on_update()
                except Exception:
                    pass
            return

        # Windows ReadFile on Col03 returns 5 bytes; payload starts at 0x85
        start = 0 if raw_bytes[0] == 0x85 else (1 if raw_bytes[1] == 0x85 else -1)
        if start == -1 or len(raw_bytes) < start + 4:
            return
        cmd = raw_bytes[start + 1]
        val = (raw_bytes[start + 3] << 8) | raw_bytes[start + 2]
        changed = False
        with self._lock:
            if cmd == 0x60 and 1 <= val <= 10:
                self.last_step_pct = val * 10
                self.last_event_time = time.time()
                changed = True
            elif cmd == 0x50:
                self.last_charging = (raw_bytes[start + 2] == 0)
                self.last_event_time = time.time()
                changed = True
        if changed and self.on_update:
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

            h = kernel32.CreateFileW(
                path,
                GENERIC_READ,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                None,
            )
            if h == -1 or h == 0:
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
                        if err != 997:  # ERROR_IO_PENDING
                            break
                        while not self._stop_event.is_set():
                            w = kernel32.WaitForSingleObject(h_event, 500)
                            if w == 0:  # WAIT_OBJECT_0
                                if kernel32.GetOverlappedResult(
                                    h, ctypes.byref(ov), ctypes.byref(read_bytes), False
                                ):
                                    if read_bytes.value >= 4:
                                        self._parse_packet(bytes(buf))
                                break
                            elif w != 258:  # not WAIT_TIMEOUT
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
    Queries mouse connection status, battery percentage, and charging state.
    Priority:
      1. Live Col03 0x85 0x60 HID event (exact 10%-step level, no driver needed)
      2. Attack Shark driver gauge (if driver window is open and visible)
      3. Direct HID 0x0C raw register fallback (when mouse is awake)
    """
    device_path, conn_type = find_mouse_hid_path("col04")
    if not device_path:
        return {
            "success": False,
            "connected": False,
            "model": DEVICE_NAME,
            "connection_type": None,
            "percentage": None,
            "charging": False,
            "source": "disconnected",
            "status": "Disconnected",
            "detail": "Mouse dongle unplugged or mouse is turned off.",
        }

    hid_charging, direct_pct = query_hid_status(device_path)
    is_charging = (conn_type == "Wired USB") or hid_charging

    if direct_pct is not None:
        return {
            "success": True,
            "connected": True,
            "model": DEVICE_NAME,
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
                "model": DEVICE_NAME,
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
            "model": DEVICE_NAME,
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
        "model": DEVICE_NAME,
        "connection_type": conn_type,
        "percentage": None,
        "charging": is_charging,
        "source": "waiting_for_event",
        "status": "Charging" if is_charging else "Connected",
        "detail": "Waiting for battery event — or open Attack Shark Driver to sync now.",
    }


if __name__ == "__main__":
    print("Result:", query_mouse_battery())
