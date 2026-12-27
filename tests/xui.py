"""Chuột, bàn phím và ảnh chụp trên màn hình X ảo của tests/sandbox.sh."""
import ctypes, os, subprocess, time

X, T = ctypes.CDLL("libX11.so.6"), ctypes.CDLL("libXtst.so.6")
X.XOpenDisplay.restype = ctypes.c_void_p
X.XStringToKeysym.restype = ctypes.c_ulong
X.XKeysymToKeycode.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
X.XFlush.argtypes = [ctypes.c_void_p]
X.XDefaultRootWindow.restype = ctypes.c_ulong
T.XTestFakeMotionEvent.argtypes = [ctypes.c_void_p] + [ctypes.c_int] * 3 + [ctypes.c_ulong]
T.XTestFakeButtonEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_int, ctypes.c_ulong]
T.XTestFakeKeyEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_int, ctypes.c_ulong]
assert os.environ.get("BOX"), "chỉ chạy trong tests/sandbox.sh, để không bấm vào màn hình thật"
D = X.XOpenDisplay(os.environ["DISPLAY"].encode())
UI = os.environ.get("LAR_UI") or os.path.join(os.path.dirname(os.environ["LAR"]), "lar-ui")


def flush(wait=0.05):
    X.XFlush(D)
    time.sleep(wait)


def move(x, y):
    T.XTestFakeMotionEvent(D, -1, int(x), int(y), 0)
    flush()


def click(x, y):
    move(x, y)
    for down in (1, 0):
        T.XTestFakeButtonEvent(D, 1, down, 0)
        flush(0.03)
    time.sleep(0.15)


def drag(x0, y0, x1, y1):
    move(x0, y0)
    T.XTestFakeButtonEvent(D, 1, 1, 0)
    flush()
    for i in range(1, 9):
        move(x0 + (x1 - x0) * i / 8, y0 + (y1 - y0) * i / 8)
    T.XTestFakeButtonEvent(D, 1, 0, 0)
    flush(0.15)


def wheel(x, y, n=5):
    move(x, y)
    for _ in range(n):
        for down in (1, 0):
            T.XTestFakeButtonEvent(D, 5, down, 0)
        flush(0.03)


def key(name, *mods):
    codes = [X.XKeysymToKeycode(D, X.XStringToKeysym(k.encode())) for k in (*mods, name)]
    for c in codes:
        T.XTestFakeKeyEvent(D, c, 1, 0)
        flush(0.02)
    for c in reversed(codes):
        T.XTestFakeKeyEvent(D, c, 0, 0)
        flush(0.02)
    time.sleep(0.1)


def shot(path, w=1100, h=760):
    subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "x11grab", "-video_size", f"{w}x{h}", "-i", os.environ["DISPLAY"], "-frames:v", "1", path], check=True)


def focus():
    """Không có trình quản lý cửa sổ, nên tự trao bàn phím cho cửa sổ dưới con trỏ."""
    r, c, m = ctypes.c_ulong(), ctypes.c_ulong(), ctypes.c_uint()
    i = [ctypes.c_int() for _ in range(4)]
    X.XQueryPointer(ctypes.c_void_p(D), X.XDefaultRootWindow(ctypes.c_void_p(D)), ctypes.byref(r), ctypes.byref(c), *map(ctypes.byref, i), ctypes.byref(m))
    X.XSetInputFocus(ctypes.c_void_p(D), c, 1, 0)
    flush(0.1)


class Window:
    def __init__(self, *args):
        self.p = subprocess.Popen([UI, *map(str, args)], env={k: v for k, v in os.environ.items() if k != "WAYLAND_DISPLAY"})
        time.sleep(1.2)
        move(480, 45)
        focus()

    def rss(self):
        return next(int(l.split()[1]) // 1024 for l in open(f"/proc/{self.p.pid}/status") if l.startswith("VmRSS"))

    def cpu(self):
        f = open(f"/proc/{self.p.pid}/stat").read().rsplit(")", 1)[1].split()
        return (int(f[11]) + int(f[12])) / 100

    def close(self):
        self.p.terminate()
        self.p.wait(5)
