"""Tiếng còn lại sau khi bấm dừng, và tiếng đầu tiên sau lệnh đọc, đo ở loa ảo: tests/sandbox.sh python3 tests/tail.py"""
import numpy as np
from box import *

d = Daemon()
TEXT = "Câu đầu tiên khá ngắn. Câu thứ hai nói về machine learning và GPU. Câu thứ ba kết thúc bản đọc này. " * 2
out = f"{BOX}/tail.raw"
p = subprocess.Popen(["parec", "--device=lar-out.monitor", "--latency-msec=5", "--rate=48000", "--channels=1", "--format=float32le", "--raw"], stdout=open(out, "wb"))
time.sleep(0.6)
now = lambda: os.path.getsize(out) // 4
marks = []
for i in range(12):
    a = now()
    d.ok("speak", text=f"{TEXT}{i}")
    time.sleep(0.9 + 0.013 * i)
    b = now()
    d.ok("stop_speak")
    time.sleep(0.5)
    marks.append((a, b, now()))
p.terminate()
p.wait()
x = np.frombuffer(open(out, "rb").read()[: now() * 4], dtype="float32")
first, tail = [], []
for a, b, c in marks:
    k = np.nonzero(np.abs(x[a:c]) > 1e-3)[0]
    first.append(k[0] / 48)
    tail.append((a + k[-1] - b) / 48)
for name, v in (("tiếng đầu tiên sau lệnh đọc", first), ("tiếng còn lại sau lệnh dừng", tail)):
    v.sort()
    print(f"{name}: p50 {v[6]:.0f} ms, max {v[-1]:.0f} ms")
print("ĐẠT " if sorted(tail)[6] < 80 else "HỎNG", "dừng là im", d.st["stt_backend"], [l.split("] ")[1] for l in d.log().splitlines() if "bộ đệm" in l])
d.stop()
