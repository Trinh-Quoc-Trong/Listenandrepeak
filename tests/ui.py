"""Bấm, gõ, kéo thật trên cửa sổ và xem daemon nhận đúng gì. Cần cửa sổ 860x700.
tests/sandbox.sh python3 tests/ui.py [tên ca...]    (đặt SHOTS=<thư mục> để giữ ảnh chụp)"""
from box import *
import xui

SHOTS = os.environ.get("SHOTS") or BOX
READ, TALK, SETUP = (249, 30), (317, 30), (395, 30)
BOX_XY, VOICE, GO, CLEAR = (300, 130), (660, 224), (798, 224), (770, 276)
ROW = lambda i: 308 + 48 * i + 24
BAR_Y, BAR_X0, BAR_X1 = 616, 90, 767
BACK, PLAY, FWD, SLOW, FAST = (53, 664), (127, 664), (200, 664), (716, 664), (820, 664)
LONG = "Đây là câu số một, nói về fine-tuning. " * 14

d = Daemon()
w = xui.Window()


def shot(name):
    xui.shot(f"{SHOTS}/{name}.png", 860, 700)


def pos():
    return d.st["player"]["pos_ms"]


def near(a, b, tol):
    assert abs(a - b) <= tol, (a, b)


def typed():
    xui.click(*BOX_XY)
    for c in "hello":
        xui.key(c)
    xui.key("Return", "Control_L")
    s = d.until(lambda s: s["player"], 3)
    assert s["player"]["title"] == "hello", s["player"]
    d.idle()
    xui.key("a", "Control_L")  # Ctrl+A trong ô text không được làm gì tới trình phát
    xui.click(*GO)
    d.until(lambda s: s["state"] == "speaking", 3)
    d.idle()


def keyboard():
    d.ok("speak", text=LONG)
    d.until(lambda s: s["player"]["complete"], 40)
    time.sleep(0.6)
    xui.click(430, 276)  # chỗ trống: trả bàn phím về trình phát
    xui.key("space")
    d.until(lambda s: s["state"] == "idle", 2)
    a = pos()
    xui.key("Right")
    time.sleep(0.2)
    near(pos(), a + 10000, 100)
    xui.key("Left")
    time.sleep(0.2)
    near(pos(), a, 100)
    xui.key("space")
    d.until(lambda s: s["state"] == "speaking", 2)
    d.ok("stop_speak")


def timeline():
    total = d.st["player"]["total_ms"]
    at = lambda f: BAR_X0 + (BAR_X1 - BAR_X0) * f
    time.sleep(0.6)
    xui.move(at(0.3), BAR_Y)
    time.sleep(0.3)
    shot("tua")
    xui.click(at(0.5), BAR_Y)
    time.sleep(0.2)
    near(pos(), total * 0.5, total * 0.015)
    xui.drag(at(0.5), BAR_Y, at(0.8), BAR_Y)
    time.sleep(0.2)
    near(pos(), total * 0.8, total * 0.015)
    xui.drag(at(0.8), BAR_Y, 20, BAR_Y)
    time.sleep(0.2)
    assert pos() == 0, pos()
    ends = d.st["player"]["ends"]
    xui.click(at(ends[1] / total) + 4, BAR_Y)
    time.sleep(0.2)
    assert pos() == ends[1], (pos(), ends)
    return f"{len(ends)} đoạn, dài {total} ms"


def buttons():
    d.ok("seek", ms=12000)
    time.sleep(0.5)
    xui.click(*BACK)
    time.sleep(0.1)
    near(pos(), 2000, 60)
    xui.click(*FWD)
    time.sleep(0.1)
    near(pos(), 12000, 60)
    xui.click(*PLAY)
    d.until(lambda s: s["state"] == "speaking", 2)
    time.sleep(0.6)
    xui.click(*PLAY)
    d.until(lambda s: s["state"] == "idle", 2)
    xui.click(*FAST)
    xui.click(*FAST)
    d.until(lambda s: abs(s["config"]["speed"] - 1.2) < 1e-3, 2)
    for _ in range(3):
        xui.click(*SLOW)
    d.until(lambda s: abs(s["config"]["speed"] - 0.9) < 1e-3, 2)
    xui.click(*FAST)
    d.until(lambda s: abs(s["config"]["speed"] - 1.0) < 1e-3, 2)


def voice():
    old = d.st["config"]["voice"]
    xui.click(*VOICE)
    time.sleep(0.2)
    shot("giong")
    xui.click(660, 224 + 22 + 36 * 1 + 18)
    s = d.until(lambda s: s["config"]["voice"] != old, 2)
    d.config(voice=old)
    time.sleep(2)
    return f"{old} → {s['config']['voice']}"


def history():
    n = len(d.call("history")["items"])
    top = d.call("history")["items"][0]["id"]
    xui.click(300, ROW(1))
    s = d.until(lambda s: s["state"] == "speaking" and s["player"]["id"] != top, 2)
    xui.click(300, ROW(1))  # nghe lại không đổi thứ tự; bấm lần nữa là dừng
    d.until(lambda s: s["state"] == "idle", 2)
    xui.click(816, ROW(1))
    time.sleep(0.6)
    left = [i["id"] for i in d.call("history")["items"]]
    assert len(left) == n - 1 and s["player"]["id"] not in left, (left, s["player"]["id"])
    assert d.st["player"] is None


def clear():
    for i in range(14):
        d.ok("speak", text=f"Câu ngắn số {i}.")
        d.until(lambda s: s["player"]["complete"], 5)
    d.ok("stop_speak")
    time.sleep(0.8)
    xui.wheel(400, 450, 12)
    time.sleep(0.3)
    shot("cuon")
    xui.click(*CLEAR)
    time.sleep(0.3)
    shot("xoa-hoi")
    assert len(d.call("history")["items"]) >= 14, "một lần bấm không được xóa"
    xui.click(*CLEAR)
    time.sleep(0.5)
    assert d.call("history")["items"] == []
    shot("trong")


def settings():
    c = d.st["config"]
    xui.click(*TALK)
    time.sleep(0.5)
    shot("noi")
    xui.click(756, 291)
    d.until(lambda s: s["config"]["stt_language"] == "en", 2)
    xui.click(808, 345)
    d.until(lambda s: s["config"]["cues"] != c["cues"], 2)
    xui.click(*SETUP)
    time.sleep(0.5)
    shot("cai-dat")
    xui.click(808, 246)
    d.until(lambda s: s["config"]["history"] != c["history"], 2)
    d.config(**c)
    xui.click(*READ)


def talk_error():
    d.ok("toggle_dictate")
    d.until(lambda s: s["state"] == "recording", 2)
    time.sleep(0.6)
    xui.click(*GO)  # đang thu âm thì không đọc được: phải báo rõ trên cửa sổ
    time.sleep(0.6)
    shot("dang-nghe")
    d.ok("toggle_dictate")
    d.idle()
    xui.click(828, 560)


def one_window():
    global w
    w2 = xui.Window()
    assert w.p.wait(3) == 0, "cửa sổ cũ phải tự đóng"
    w = w2
    shot("cua-so-moi")
    xui.click(*BOX_XY)
    xui.key("Return", "Control_L")
    s = d.until(lambda s: s["player"], 3)
    assert s["player"]["title"].startswith("hello"), "text gõ dở phải còn"
    d.idle()


def daemon_restart():
    global d
    d.stop(9)
    time.sleep(1)
    shot("mat-ket-noi")
    assert w.p.poll() is None
    d = Daemon()
    time.sleep(0.8)
    shot("noi-lai")
    xui.click(*GO)
    d.until(lambda s: s["state"] == "speaking", 3)
    d.idle()


def cost():
    time.sleep(1)
    a = w.cpu()
    time.sleep(3)
    idle = (w.cpu() - a) / 3 * 100
    d.ok("speak", text=LONG)
    time.sleep(1)
    a = w.cpu()
    time.sleep(3)
    busy = (w.cpu() - a) / 3 * 100
    d.ok("stop_speak")
    return f"RAM {w.rss()} MB; CPU lúc chờ {idle:.1f}%, lúc đọc {busy:.1f}% một nhân"


try:
    run([
        ("gõ text rồi đọc", typed), ("bàn phím", keyboard), ("thanh thời gian", timeline), ("nút trình phát", buttons),
        ("chọn giọng", voice), ("danh sách đã đọc", history), ("xóa hết", clear), ("nói và cài đặt", settings),
        ("báo lỗi", talk_error), ("chỉ một cửa sổ", one_window), ("daemon chết rồi sống lại", daemon_restart), ("CPU và RAM", cost),
    ])
finally:
    w.close()
