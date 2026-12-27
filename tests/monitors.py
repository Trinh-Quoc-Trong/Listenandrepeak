"""Kéo cửa sổ qua lại giữa hai màn hình có tỉ lệ 1.0 và 1.25 trong lúc đang đọc: không được để lại rác.
MONITOR2=1440x1000 tests/sandbox.sh tests/gnome.sh python3 tests/monitors.py [thư mục ảnh]"""
import numpy as np
from gi.repository import Gio, GLib
from box import *
import keys

SHOTS = sys.argv[1] if len(sys.argv) > 1 else BOX
UI = os.environ.get("LAR_UI") or os.path.join(os.path.dirname(LAR), "lar-ui")
keys.KEY.update(left=105, right=106)
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
CFG = ("org.gnome.Mutter.DisplayConfig", "/org/gnome/Mutter/DisplayConfig", "org.gnome.Mutter.DisplayConfig")


def set_scales(want):
    ser, mons, *_ = bus.call_sync(*CFG, "GetCurrentState", None, None, 0, 5000, None).unpack()
    out, x = [], 0
    for i, (m, s) in enumerate(zip(mons, want, strict=True)):
        mode = next(q for q in m[1] if q[6].get("is-current"))
        s = min(mode[5], key=lambda q: abs(q - s))
        out.append((x, 0, s, 0, i == 0, [(m[0][0], mode[0], {})]))
        x += round(mode[1] / s)
    bus.call_sync(*CFG, "ApplyMonitorsConfig", GLib.Variant("(uua(iiduba(ssa{sv}))a{sv})", (ser, 1, out, {})), None, 0, 5000, None)
    time.sleep(1.5)
    return x


def window():
    js = "JSON.stringify(global.get_window_actors().map(a=>a.meta_window).filter(w=>w.title=='Listenandrepeak').map(w=>{let r=w.get_frame_rect();return [r.x,r.y,r.width,r.height]})[0])"
    ok, r = bus.call_sync("org.gnome.Shell", "/org/gnome/Shell", "org.gnome.Shell", "Eval", GLib.Variant("(s)", (js,)), None, 0, 5000, None).unpack()
    assert ok, r
    return json.loads(json.loads(r))


def junk(name, width):
    """Tỉ lệ điểm sáng ở lề trái, nơi chỉ có màu nền."""
    path = f"{SHOTS}/{name}.png"
    keys.shot(path)
    raw = subprocess.run(["ffmpeg", "-v", "error", "-i", path, "-f", "rawvideo", "-pix_fmt", "gray", "-"], capture_output=True, check=True).stdout
    w = int.from_bytes(open(path, "rb").read(24)[16:20], "big")
    a, k = np.frombuffer(raw, "uint8").reshape(-1, w), w / width
    x, y, _, h = window()
    m = a[int((y + 110) * k) : int((y + h - 130) * k), int((x + 3) * k) : int((x + 17) * k)]
    return float((m > 24).mean())


k = keys.Keys()
d = Daemon()
for i in range(4):
    d.ok("speak", text=f"Bản thử số {i}, dùng để lấp đầy danh sách đã đọc.")
    d.until(lambda s: s["player"]["complete"], 20)
total = set_scales([1.0, 1.25])
d.ok("speak", text="Câu này đủ dài để thanh thời gian chạy liên tục trong lúc kéo cửa sổ sang màn hình khác. " * 12)
u = subprocess.Popen([UI])
time.sleep(2.5)
assert junk("0-truoc", total) == 0
bad = 0
for i, way in enumerate(("right", "left", "right", "left")):
    k.combo("super", "shift", way)
    time.sleep(1.2)
    x, j = window()[0], junk(f"{i + 1}-{way}", total)
    ok = j == 0 and (x >= 1280) == (way == "right")
    bad += not ok
    print("ĐẠT  " if ok else "HỎNG ", f"kéo sang {way}: cửa sổ ở x={x}, rác {j:.1%}", flush=True)
assert d.st["state"] == "speaking", "phải đang đọc trong suốt phép thử"
u.kill()
d.stop()
sys.exit(bad > 0)
