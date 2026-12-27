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


run([("đọc", read), ("tua, tạm dừng, nghe tiếp", seek), ("nghe lại từ lịch sử", replay), ("nhập giọng nói", dictate)])
