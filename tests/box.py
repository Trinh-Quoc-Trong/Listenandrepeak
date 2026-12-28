"""Công cụ cho các phép thử chạy trong tests/sandbox.sh."""
import json, os, socket, subprocess, sys, time

BOX, LAR = os.environ["BOX"], os.environ["LAR"]
SOCK = f"{BOX}/run/listenandrepeak.sock"
HIST = f"{BOX}/data/listenandrepeak/history"


class Daemon:
    def __init__(self, env=None, wait=True):
        self.log_path = f"{BOX}/lar-{time.time_ns()}.log"
        self.p = subprocess.Popen([LAR, "daemon", "--no-hotkeys"], stderr=open(self.log_path, "w"), env={**os.environ, **(env or {})})
        if wait:
            self.until(lambda s: s["tts_ready"] and s["stt_ready"], 60)  # lần đầu của mỗi bản build, GPU phải biên dịch shader

    def raw(self, line, timeout=10):
        s = socket.socket(socket.AF_UNIX)
        s.settimeout(timeout)
        s.connect(SOCK)
        s.sendall(line if isinstance(line, bytes) else line.encode())
        buf = b""
        while not buf.endswith(b"\n"):
            x = s.recv(1 << 20)
            if not x:
                break
            buf += x
        return json.loads(buf) if buf else None

    def call(self, cmd, **kw):
        return self.raw(json.dumps({"cmd": cmd, **kw}) + "\n")

    def ok(self, cmd, **kw):
        r = self.call(cmd, **kw)
        assert r["kind"] != "error", (cmd, r)
        return r

    @property
    def st(self):
        return self.call("status")["status"]

    def until(self, f, t=10):
        end = time.time() + t
        while time.time() < end:
            try:
                s = self.st
                if f(s):
                    return s
            except (OSError, TypeError):
                if self.p.poll() is not None:
                    break
            time.sleep(0.02)
        raise AssertionError(f"hết {t} s chờ; {'daemon đã chết' if self.p.poll() is not None else self.st}; log: {self.log()[-800:]}")

    def idle(self, t=30):
        return self.until(lambda s: s["state"] == "idle", t)

    def config(self, **kw):
        self.ok("set_config", config={**self.st["config"], **kw})

    def log(self):
        return open(self.log_path).read()

    def rss(self):
        return next(int(l.split()[1]) // 1024 for l in open(f"/proc/{self.p.pid}/status") if l.startswith("VmRSS"))

    def cpu(self):
        f = open(f"/proc/{self.p.pid}/stat").read().rsplit(")", 1)[1].split()
        return (int(f[11]) + int(f[12])) / 100

    def stop(self, sig=15):
        if self.p.poll() is None:
            self.p.send_signal(sig)
        return self.p.wait(10)


def select(text, which="primary"):
    subprocess.run(["xclip", "-selection", which], input=text.encode(), check=True, stdout=subprocess.DEVNULL)
    time.sleep(0.05)


def clip(which="clipboard"):
    return subprocess.run(["xclip", "-o", "-selection", which], capture_output=True, timeout=5).stdout.decode()


def say(wav, wait=True):
    p = subprocess.Popen(["paplay", "--device=lar-feed", wav], stderr=subprocess.DEVNULL)
    return p.wait() if wait else p


def record(seconds, cmd=None):
    """Thu từ loa ảo, trả về mảng numpy 48 kHz mono."""
    import numpy as np
    out = f"{BOX}/rec-{time.time_ns()}.raw"
    p = subprocess.Popen(["parec", "--device=lar-out.monitor", "--latency-msec=10", "--rate=48000", "--channels=1", "--format=float32le", "--raw"], stdout=open(out, "wb"), stderr=subprocess.DEVNULL)
    time.sleep(0.4)
    if cmd:
        cmd()
    time.sleep(seconds)
    p.terminate()
    p.wait()
    return np.frombuffer(open(out, "rb").read()[: os.path.getsize(out) // 4 * 4], dtype="float32")


def run(cases):
    """Chạy từng ca, mỗi ca là (tên, hàm). Thoát mã 1 nếu có ca hỏng."""
    want, bad = sys.argv[1:], 0
    for name, f in cases:
        if want and not any(w in name for w in want):
            continue
        t = time.time()
        try:
            note = f()
            print(f"ĐẠT   {name} ({time.time() - t:.1f} s) {note or ''}", flush=True)
        except Exception as e:
            bad += 1
            print(f"HỎNG  {name} ({time.time() - t:.1f} s): {type(e).__name__}: {e}", flush=True)
    sys.exit(bad > 0)
