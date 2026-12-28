"""Phím tắt thật, trong GNOME ảo: tests/sandbox.sh tests/gnome.sh python3 tests/hotkeys.py [thư mục ảnh]
Trong X11: tests/sandbox.sh tests/x11.sh python3 tests/hotkeys.py
Đặt OLD=<lar 0.1.1> để thử cả việc nâng cấp từ bản có 5 phím."""
from box import *
from keys import Keys, XKeys, shot

SHOTS = sys.argv[1] if len(sys.argv) > 1 else BOX
k = XKeys() if os.environ.get("XDG_SESSION_TYPE") == "x11" else Keys()
MOD = ("shift", "ctrl", "alt")
bad = 0


def check(name, ok, note=""):
    global bad
    bad += not ok
    print("ĐẠT  " if ok else "HỎNG ", name, note, flush=True)


def start(lar):
    d = Daemon.__new__(Daemon)
    d.log_path = f"{BOX}/lar-{time.time_ns()}.log"
    d.p = subprocess.Popen([lar, "daemon"], stderr=open(d.log_path, "w"))
    d.until(lambda s: s["tts_ready"], 20)
    return d


def keys(d):
    return [x[0] for x in d.st["hotkeys"]]


def wl(t):
    select(t)
    time.sleep(0.12)


ADD, CANCEL = (872, None), (476, None)


def answer(d, where, n, name):
    """Bấm nút của hộp thoại. Hộp thoại nằm giữa màn hình, cao thêm 54 px cho mỗi phím."""
    time.sleep(1.2)
    shot(f"{SHOTS}/{name}.png")
    y = 400 + 16 - (160 + 54 * n) // 2 + 23
    for dy in (0, -14, 14, -28, 28):
        if keys(d) or "không được phép" in d.log():
            break
        k.click(where[0], y + dy)
        time.sleep(0.5)


if os.environ.get("OLD"):
    d = start(os.environ["OLD"])
    answer(d, ADD, 5, "cu")
    check("bản cũ: 5 phím được phép", len(keys(d)) == 5, keys(d))
    d.stop()
d = start(LAR)
time.sleep(1.5)
shot(f"{SHOTS}/moi.png")
if not keys(d):
    check("nâng cấp không phải hỏi lại", not os.environ.get("OLD"))
    answer(d, ADD, 2, "hoi")
check("2 phím được phép", len(keys(d)) == 2, d.st["hotkeys"])
S = (*MOD, "s")
LONG = "Đây là bản số {}, dài đủ để còn kịp bấm phím trong lúc app đang đọc, rồi mới dừng lại ở cuối câu này."


def state(t=0.3):
    time.sleep(t)
    return d.st["state"]


for i in range(3):
    wl(LONG.format(i))
    k.combo(*S)
    a = state()
    k.combo(*S)
    check(f"lần {i}: đọc rồi dừng", (a, state()) == ("speaking", "idle"), a)
wl("Câu ngắn.")
k.combo(*S)
time.sleep(0.2)
d.idle()
time.sleep(4)
wl("Câu ngắn thứ hai.")
k.combo(*S)
check("đọc hết, rảnh 4 s, đọc tiếp", state(0.2) == "speaking")
d.idle()
wl(LONG.format("bấm dồn"))
got = []
for _ in range(5):
    k.combo(*S, release=S)  # nhả modifier trước: portal không báo nhả phím
    got.append(state(0.22))
check("bấm dồn 5 lần, nhả modifier trước: lần nào cũng nhận", got == ["speaking", "idle"] * 2 + ["speaking"], got)
d.ok("stop_speak")
time.sleep(0.8)


def pos():
    return d.st["player"]["pos_ms"]


wl(LONG.format("giữ lâu"))
k.combo(*S, hold=1.6, release=S)
check("giữ phím khi bắt đầu đoạn mới: chỉ đọc, không lùi", state() == "speaking" and pos() > 1200, pos())
wl(LONG.format("mới bôi đen"))
k.combo(*S)
s = (time.sleep(0.4), d.st)[1]
check("đang đọc, bôi đen đoạn khác: chuyển sang đoạn mới", s["state"] == "speaking" and "mới bôi đen" in s["player"]["title"], s["player"]["title"][:30])
time.sleep(1.2)
k.combo(*S)
a, p = state(), pos()
check("bấm lại, không bôi đen gì mới: dừng tại chỗ", a == "idle" and p > 1000, p)
k.combo(*S)
a, q = state(0.4), pos()
check("bấm nữa: nghe tiếp từ chỗ cũ", a == "speaking" and 0 < q - p < 900, (p, q))
k.combo(*S, hold=0.75)
a, q = state(0.05), pos()
check("giữ phím khi đang đọc: lùi 10 giây và đọc tiếp", a == "speaking" and q < 700, q)
d.idle()
k.combo(*S)
check("đã đọc hết, bấm lại: đọc lại từ đầu", state() == "speaking" and pos() < 900, pos())
k.combo(*S)
time.sleep(0.3)
for x in "azx":
    k.combo(*MOD, x)
check("các phím A, Z, X không còn tác dụng", state() == "idle")

# Giữ phím nói suốt một câu. Chạm phím khác giữa câu thì vẫn phải thu đủ và không được đọc.
WAV = os.environ.get("WAV") or os.path.join(os.path.dirname(__file__), "../bench/data/tech/168.wav")
d.until(lambda s: s["stt_ready"], 60)
d.config(cues=False)
D = (*MOD, "d")


def talk(name, mid=None, release=None):
    select("cũ", "clipboard")
    n = len(d.log())
    for x in D:
        k.key(x, True)
    d.until(lambda s: s["state"] == "recording", 2)
    p = say(WAV, wait=False)
    time.sleep(1)
    if mid:
        mid()
    p.wait()
    end = d.st["state"]
    for x in release or reversed(D):
        k.key(x, False)
    t = time.time()
    d.idle()
    t, log = round((time.time() - t) * 1000), d.log()[n:]
    ok = end in ("recording", "transcribing") and "Speaking" not in log and (not full or clip() == full)  # cuối file mẫu có đoạn im
    check(f"giữ phím nói, {name}", ok, f"{t} ms sau khi nhả; {end}; «{clip()}»")
    time.sleep(0.8)
    return clip()


def press(x, hold):
    def f():
        k.key(x, True)
        time.sleep(hold)
        k.key(x, False)
    return f


full = ""
full = talk("không chạm gì")
wl(LONG.format("bôi đen trong lúc nói"))
talk("chạm phím X giữa câu", press("x", 0.08))
talk("chạm phím đọc giữa câu", press("s", 0.08))
talk("giữ phím đọc 1,3 s giữa câu", press("s", 1.3))
for i in range(3):
    talk(f"nhả Ctrl/Alt/Shift trước, lần {i}", release=D)
d.stop()
print("\n".join(l for l in d.log().splitlines() if "cách nhận" in l))
print("\n".join(l for l in d.log().splitlines() if "phím" in l)[-600:])
sys.exit(bad > 0)
