# -*- coding: utf-8 -*-
"""WPS 窗口定位 / 聚焦 / 点击 / 截图（物理像素坐标 = ImageGrab 截图坐标）"""
import ctypes, ctypes.wintypes as wt, time, os
from PIL import ImageGrab

u = ctypes.windll.user32
u.SetProcessDPIAware()
SHOTS = r"E:/_workspace/_workspace/MathCraft/shots"


def enum_windows():
    res = []
    EnumProc = ctypes.WINFUNCTYPE(ctypes.c_bool, wt.HWND, wt.LPARAM)

    def cb(h, l):
        n = u.GetWindowTextLengthW(h)
        if n > 0 and u.IsWindowVisible(h):
            b = ctypes.create_unicode_buffer(n + 1)
            u.GetWindowTextW(h, b, n + 1)
            r = wt.RECT()
            u.GetWindowRect(h, ctypes.byref(r))
            res.append((h, b.value, (r.left, r.top, r.right, r.bottom)))
        return True

    u.EnumWindows(EnumProc(cb), 0)
    return res


def find_main():
    for h, t, r in enum_windows():
        if "wps_test" in t or (t.endswith("WPS Office") and r[2] - r[0] > 800):
            return h
    return None


def focus(h=None):
    h = h or find_main()
    if h:
        k32 = ctypes.windll.kernel32
        u.ShowWindow(h, 3)  # maximize (idempotent)
        fg = u.GetForegroundWindow()
        if fg != h:
            tid_fg = u.GetWindowThreadProcessId(fg, None)
            tid_me = k32.GetCurrentThreadId()
            u.AttachThreadInput(tid_me, tid_fg, True)
            try:
                u.BringWindowToTop(h)
                u.SetForegroundWindow(h)
            finally:
                u.AttachThreadInput(tid_me, tid_fg, False)
        time.sleep(0.5)
    return h


def click(x, y, delay=0.3, gap=0.07):
    u.SetCursorPos(int(x), int(y))
    time.sleep(0.22)
    u.mouse_event(2, 0, 0, 0, 0)
    time.sleep(gap)
    u.mouse_event(4, 0, 0, 0, 0)
    time.sleep(delay)


def key(vk, delay=0.3):
    u.keybd_event(vk, 0, 0, 0)
    time.sleep(0.05)
    u.keybd_event(vk, 0, 2, 0)
    time.sleep(delay)


def shot(name, crop=None, scale=1):
    im = ImageGrab.grab(all_screens=True)
    path = os.path.join(SHOTS, name + ".png")
    im.save(path)
    if crop:
        c = im.crop(crop)
        if scale != 1:
            c = c.resize((c.width * scale, c.height * scale))
        c.save(os.path.join(SHOTS, name + "_crop.png"))
    return im
