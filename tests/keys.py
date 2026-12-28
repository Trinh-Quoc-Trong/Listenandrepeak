"""Bàn phím ảo của Mutter, chỉ dùng trong tests/gnome.sh."""
import os, subprocess, time
from gi.repository import Gio, GLib

KEY = dict(ctrl=29, alt=56, shift=42, super=125, s=31, d=32, a=30, z=44, x=45, r=19, enter=28, tab=15, esc=1, v=47, space=57)


class Keys:
    def __init__(self):
        self.bus = Gio.bus_get_sync(Gio.BusType.SESSION)
        self.path = self._call("/org/gnome/Mutter/RemoteDesktop", "org.gnome.Mutter.RemoteDesktop", "CreateSession", None)[0]
        self._s("Start")

    def _call(self, path, iface, m, args):
        return self.bus.call_sync("org.gnome.Mutter.RemoteDesktop", path, iface, m, args, None, 0, 5000, None).unpack()

    def _s(self, m, args=None):
        return self._call(self.path, "org.gnome.Mutter.RemoteDesktop.Session", m, args)

    def key(self, k, down):
        self._s("NotifyKeyboardKeycode", GLib.Variant("(ub)", (KEY[k], down)))
        time.sleep(0.012)

    def click(self, x, y):
        for d in ((-5000.0, -5000.0), (float(x), float(y))):
            self._s("NotifyPointerMotionRelative", GLib.Variant("(dd)", d))
            time.sleep(0.1)
        for down in (True, False):
            self._s("NotifyPointerButton", GLib.Variant("(ib)", (0x110, down)))
            time.sleep(0.05)

    def combo(self, *ks, hold=0.08, release=None):
        """Nhấn lần lượt, giữ, rồi nhả theo thứ tự `release` (mặc định: ngược lại)."""
        for k in ks:
            self.key(k, True)
        time.sleep(hold)
        for k in release or reversed(ks):
            self.key(k, False)


class XKeys(Keys):
    """Bàn phím ảo XTEST, cho phiên X11 trong sandbox."""

    def __init__(self):
        pass

    def key(self, k, down):
        subprocess.run(["xdotool", "keydown" if down else "keyup", str(KEY[k] + 8)], check=True)
        time.sleep(0.012)


def shot(path):
    if os.environ.get("XDG_SESSION_TYPE") == "x11":
        return
    bus = Gio.bus_get_sync(Gio.BusType.SESSION)
    bus.call_sync("org.gnome.Shell.Screenshot", "/org/gnome/Shell/Screenshot", "org.gnome.Shell.Screenshot", "Screenshot", GLib.Variant("(bbs)", (False, False, path)), None, 0, 8000, None)
