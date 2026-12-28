"""Đường chính: đọc, tua, nghe lại, nhập giọng nói. tests/sandbox.sh python3 tests/basic.py <wav>"""
import numpy as np
from box import *

WAV = os.path.abspath(sys.argv.pop(1))
d = Daemon()
TEXT = "Câu đầu tiên khá ngắn. Câu thứ hai nói về machine learning và GPU. Câu thứ ba kết thúc bản đọc này."


def peak(x):
    return float(np.abs(x).max()) if len(x) else 0.0


def read():
    x = record(1.0, lambda: d.ok("speak", text=TEXT))
    s = d.until(lambda s: s["player"]["complete"], 20)
    assert s["state"] == "speaking" and peak(x) > 0.05, (s["state"], peak(x))
    return f"có tiếng sau {s['tts_first_audio_ms']} ms, bản dài {s['player']['total_ms']} ms"


def seek():
    d.ok("seek", ms=2000)
    a = d.st["player"]["pos_ms"]
    time.sleep(1)
    b = d.st["player"]["pos_ms"]
    assert 1900 <= a <= 2150 and 850 <= b - a <= 1150, (a, b)
    d.ok("stop_speak")
    c = d.st["player"]["pos_ms"]
    time.sleep(0.1)  # khoảng 25 ms audio đã nằm ở máy chủ âm thanh; tests/tail.py đo riêng phần này
    x = record(0.6)
    assert peak(x) < 1e-3 and d.st["player"]["pos_ms"] == c, (peak(x), c)
    d.ok("resume")
    end = d.idle()["player"]
    assert end["pos_ms"] == end["total_ms"], end


def replay():
    it = d.call("history")["items"]
    assert len(it) == 1 and it[0]["complete"], it
    cpu = d.cpu()
    x = record(1.0, lambda: d.ok("play", id=it[0]["id"]))
    d.ok("stop_speak")
    assert peak(x) > 0.05
    d.ok("speak", text=TEXT)
    assert d.st["player"]["id"] == it[0]["id"], "đọc lại đúng text đó phải dùng bản cũ"
    d.ok("stop_speak")
    return f"CPU {d.cpu() - cpu:.2f} s"


def dictate():
    out = []
    for _ in range(2):
        select("cũ", "clipboard")
        d.ok("toggle_dictate")
        d.until(lambda s: s["state"] == "recording", 2)
        say(WAV)
        d.ok("toggle_dictate")
        time.sleep(0.1)
        s = d.idle()
        assert clip() != "cũ", s["last_error"]
        out.append(s["stt_latency_ms"])
    return f"{out} ms; «{clip()}»"


def exclusive():
    """Đang nói thì không đọc. Đoạn bôi đen bị từ chối lúc đang nói phải được đọc ở lần bấm sau."""
    select(TEXT * 3)
    d.ok("toggle_speak")
    old = d.until(lambda s: s["state"] == "speaking")["player"]["id"]
    time.sleep(0.5)
    d.ok("toggle_dictate")
    select("Đoạn mới, bôi đen trong lúc đang nói.")
    x = record(0.6, lambda: d.call("toggle_speak"))
    assert d.st["state"] == "recording" and peak(x[-24000:]) < 1e-3, (d.st["state"], peak(x[-24000:]))
    d.ok("toggle_dictate")
    d.idle()
    d.ok("toggle_speak")
    new = d.until(lambda s: s["state"] == "speaking")["player"]["id"]
    d.ok("stop_speak")
    assert new != old, "đọc tiếp bản cũ, không đọc đoạn mới bôi đen"


def refused():
    """Nút trong cửa sổ: lệnh bị từ chối hoặc lệnh tạm dừng không được làm mất đoạn mới bôi đen."""
    id0 = d.call("history")["items"][0]["id"]
    for cmd, kw, talk in [("resume", {}, 1), ("toggle_pause", {}, 1), ("play", {"id": id0}, 1), ("speak", {"text": "Bản khác."}, 1), ("toggle_pause", {}, 0)]:
        select(f"{TEXT * 2} {cmd} {talk}")
        d.ok("toggle_speak")
        old = d.until(lambda s: s["state"] == "speaking")["player"]["id"]
        time.sleep(0.5)
        if talk:
            d.ok("toggle_dictate")
        select(f"Đoạn mới số {time.time_ns()}.")
        assert (d.call(cmd, **kw)["kind"] == "error") == bool(talk), cmd
        time.sleep(0.2)
        if talk:
            d.ok("toggle_dictate")
            d.idle()
        d.ok("toggle_speak")
        s = d.until(lambda s: s["state"] == "speaking")
        d.ok("stop_speak")
        assert s["player"]["id"] != old and "Đoạn mới" in s["player"]["title"], (cmd, talk, s["player"]["title"][:30])
    # Đọc từ cửa sổ khi có sẵn đoạn bôi đen: bấm phím là dừng, không phải đọc đoạn đó.
    d.ok("speak", text=TEXT * 2)
    time.sleep(0.5)
    d.ok("toggle_speak")
    assert d.st["state"] == "idle"


run([("đọc", read), ("tua, tạm dừng, nghe tiếp", seek), ("nghe lại từ lịch sử", replay), ("nhập giọng nói", dictate), ("đọc và nói loại trừ nhau", exclusive), ("nút trong cửa sổ và đoạn mới bôi đen", refused)])
