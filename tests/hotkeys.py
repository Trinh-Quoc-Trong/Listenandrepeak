"""Phím tắt thật qua portal, trong GNOME ảo: tests/sandbox.sh tests/gnome.sh python3 tests/hotkeys.py [thư mục ảnh]
Đặt OLD=<lar bản cũ> để thử cả việc nâng cấp từ bản chỉ có 2 phím."""
from box import *
from keys import Keys, shot

SHOTS = sys.argv[1] if len(sys.argv) > 1 else BOX
k = Keys()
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
    answer(d, ADD, 2, "cu")
    check("bản cũ: 2 phím được phép", len(keys(d)) == 2, keys(d))
    d.stop()
d = start(LAR)
time.sleep(1.5)
shot(f"{SHOTS}/moi.png")
if not keys(d):
    answer(d, ADD, 5, "hoi")
check("5 phím được phép", len(keys(d)) == 5, d.st["hotkeys"])
S = ("super", "alt", "r") if os.environ.get("OLD") else (*MOD, "s")
LONG = "Đây là bản số {}, dài đủ để còn kịp bấm phím trong lúc app đang đọc, rồi mới dừng lại ở cuối câu này."


def state(t=0.3):
    time.sleep(t)
    return d.st["state"]


for i in range(4):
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
wl(LONG.format("giữ lâu"))
k.combo(*S, hold=1.6, release=S)
check("giữ phím 1,6 s, nhả Super/Ctrl trước: chỉ tính một lần bấm", state() == "speaking")
wl(LONG.format("mới bôi đen"))
k.combo(*S)
s = (time.sleep(0.4), d.st)[1]
check("đang đọc, bôi đen đoạn khác: chuyển sang đoạn mới", s["state"] == "speaking" and "mới bôi đen" in s["player"]["title"], s["player"]["title"][:30])
k.combo(*S)
check("bấm lại, không bôi đen gì mới: dừng", state() == "idle")
k.combo(*S)
time.sleep(1.5)
k.combo(*MOD, "a")
time.sleep(0.2)
s = d.st
check("phím A tạm dừng", s["state"] == "idle" and s["player"]["pos_ms"] > 800, s["player"]["pos_ms"])
k.combo(*MOD, "a")
time.sleep(0.4)
s2 = d.st
check("phím A nghe tiếp từ chỗ cũ", s2["state"] == "speaking" and 0 < s2["player"]["pos_ms"] - s["player"]["pos_ms"] < 900, s2["player"]["pos_ms"])
k.combo(*MOD, "z")
check("phím Z lùi về đầu", (time.sleep(0.2), d.st["player"]["pos_ms"])[1] < 600)
d.until(lambda s: s["player"]["complete"], 20)
k.combo(*MOD, "x")
check("phím X tới hết bản", d.idle(4)["player"]["pos_ms"] > 4000)
d.stop()
print("\n".join(l for l in d.log().splitlines() if "phím" in l)[-600:])
sys.exit(bad > 0)
