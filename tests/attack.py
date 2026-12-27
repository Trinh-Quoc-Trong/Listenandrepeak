"""Phép thử tấn công daemon `lar` (phản biện 03). Chỉ chạy trong tests/sandbox.sh:

    tests/sandbox.sh python3 tests/attack.py <lọc tên...>

Mỗi nhóm (race_, input_, ipc_, cfg_, hist_, hw_, perf_) phải chạy trong một lượt dưới 60 s,
vì daemon cần khoảng 22 s để nạp model. Mọi ca dùng chung một daemon (hàm `D()`), trừ ca
cần khởi động lại. Ca nào có chữ `[LỖI]` trong ghi chú là đã thấy lỗi thật.
"""
import concurrent.futures as cf
import os
import random
import re
import shutil
import signal
import socket
import subprocess
import sys
import threading
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import box
from box import BOX, HIST, LAR, SOCK, Daemon, clip, record, run, say, select

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
# Hai file WAV có tiếng nói tiếng Việt, mỗi file vài giây.
WAV = os.environ.get("WAV") or f"{REPO}/bench/data/tech/168.wav"
WAV2 = os.environ.get("WAV2") or f"{REPO}/bench/data/tech/227.wav"
DEFAULT = dict(voice="maichi", speed=1.0, stt_language="vi", stt_device="auto", pinned_mic="", cues=True,
               restore_clipboard=True, tts_threads=4, history=True)

_D = None
BUGS = []


def bug(msg):
    BUGS.append(msg)
    return f"[LỖI] {msg}"


def D(**kw):
    """Daemon dùng chung; khởi động lại nếu đã chết."""
    global _D
    if _D is None or _D.p.poll() is not None:
        _D = Daemon(**kw)
    return _D


def stop_D():
    """Dừng daemon dùng chung nếu đang chạy."""
    global _D
    if _D is not None:
        try:
            _D.stop()
        except Exception:
            pass
        _D = None


def rm_cfg():
    cfg = f"{BOX}/cfg/listenandrepeak/config.toml"
    if os.path.exists(cfg):
        os.unlink(cfg)


def reset(d):
    """Đưa daemon về trạng thái sạch: im lặng, rảnh, lịch sử rỗng, cài đặt mặc định."""
    d.ok("stop_speak")
    if d.st["state"] == "recording":
        d.ok("toggle_dictate")
    d.idle(30)
    d.ok("clear_history")
    d.config(**DEFAULT)
    d.until(lambda s: s["tts_ready"] and s["stt_ready"], 30)
    return d


def para(n, tag="A"):
    return " ".join(f"Đây là câu số {i} của đoạn {tag}, nói về chuyện thời tiết hôm nay." for i in range(n))


def alive(d):
    return d.p.poll() is None


def hist(d):
    return d.call("history")["items"]


def threads_fds(d):
    n = next(int(l.split()[1]) for l in open(f"/proc/{d.p.pid}/status") if l.startswith("Threads"))
    return n, len(os.listdir(f"/proc/{d.p.pid}/fd"))


def capture_streams():
    """Số stream thu âm của lar còn mở trong PipeWire (mic chưa tắt nếu > 0)."""
    import json
    objs = json.loads(subprocess.run(["pw-dump"], capture_output=True, text=True, timeout=20).stdout)
    n = 0
    for o in objs:
        pr = (o.get("info") or {}).get("props") or {}
        if o.get("type") == "PipeWire:Interface:Node" and pr.get("media.class") == "Stream/Input/Audio" \
                and pr.get("application.name", pr.get("node.name", "")).startswith("Listenandrepeak"):
            n += 1
    return n


def speaking(d, t=5):
    return d.until(lambda s: s["state"] == "speaking", t)


# ------------------------------------------------------------------ race_
def race_flood_controls():
    d = reset(D())
    d.ok("speak", text=para(6, "F"))
    stop = time.time() + 4
    cnt, errs, bad = [0], [0], []

    def worker(i):
        rnd = random.Random(i)
        while time.time() < stop:
            ids = [h["id"] for h in hist(d)]
            cmd = rnd.choice(["speak", "toggle_pause", "seek", "skip", "play", "delete_history", "clear_history",
                              "toggle_dictate", "status", "stop_speak", "resume", "set_config"])
            kw = {}
            if cmd == "speak":
                kw = dict(text=para(rnd.randint(1, 4), rnd.choice("XYZ")))
            elif cmd == "seek":
                kw = dict(ms=rnd.choice([0, 500, 3000, 10**6, 2**63]))
            elif cmd == "skip":
                kw = dict(ms=rnd.choice([-10000, -1, 5000, 10**9, -(2**62)]))
            elif cmd in ("play", "delete_history"):
                kw = dict(id=rnd.choice(ids + [1, 2**63]) if ids else 1)
            elif cmd == "set_config":
                kw = dict(config={**d.st["config"], "speed": rnd.choice([0.5, 1.0, 2.0])})
            try:
                r = d.call(cmd, **kw)
                cnt[0] += 1
                if r and r["kind"] == "error":
                    errs[0] += 1
            except Exception as e:
                bad.append(f"{cmd}: {type(e).__name__}: {e}")
    with cf.ThreadPoolExecutor(8) as ex:
        list(ex.map(worker, range(8)))
    assert alive(d), "daemon chết sau khi bấm dồn dập"
    assert not bad, bad[:3]
    out = [f"{cnt[0]} lệnh ({errs[0]} lỗi hợp lệ)"]
    t1 = time.time()
    s = d.st
    out.append(f"ngay sau flood: state={s['state']} stream mic={capture_streams()} lỗi={s['last_error'][:50]!r}")
    d.ok("stop_speak")
    if s["state"] == "recording":
        d.ok("toggle_dictate")
    try:
        s = d.until(lambda s: s["state"] == "idle", 20)
    except AssertionError as e:
        return bug(f"sau flood state không về idle trong 20 s: {str(e)[:200]}")
    out.append(f"về idle sau {time.time() - t1:.1f} s")
    time.sleep(1)
    n = capture_streams()
    if n:
        out.append(bug(f"state=idle nhưng còn {n} stream mic mở sau flood"))
    n, f = threads_fds(d)
    out.append(f"{n} luồng, {f} fd, RSS {d.rss()} MB")
    stop_D()  # tránh hàng đợi dictate tồn đọng làm nhiễu ca sau
    return " | ".join(out)


def race_dictate_leak():
    """Nhiều luồng bấm toggle_dictate cùng lúc: có stream mic nào bị bỏ rơi không?"""
    d = reset(D())
    base = threads_fds(d)[1]
    stop = time.time() + 3
    with cf.ThreadPoolExecutor(8) as ex:
        def w(_):
            while time.time() < stop:
                d.call("toggle_dictate")
        list(ex.map(w, range(8)))
    time.sleep(0.5)
    extra = 0
    while d.st["state"] != "idle" and extra < 4:
        extra += 1
        d.ok("toggle_dictate")
        time.sleep(2)
    time.sleep(1.5)
    n, fds = capture_streams(), threads_fds(d)[1]
    out = f"state={d.st['state']} sau {extra} lần bấm thêm; stream mic mở={n}; fd {base}→{fds}"
    if n:
        out += " " + bug(f"đã về idle nhưng còn {n} stream mic mở (fd {base}→{fds}): bấm toggle_dictate đồng thời, một Recording không bao giờ được stop_record")
    if extra:
        out += " " + bug(f"8 luồng bấm toggle_dictate đồng thời làm PushToTalk lệch: phải bấm thêm {extra} lần mới thoát recording")
    stop_D()  # tránh hàng đợi dictate tồn đọng làm nhiễu ca sau
    return out


def race_clear_resurrect():
    d = reset(D())
    notes = []
    # Ca 1: đọc A, chuyển B, xóa hết ngay. A có hồi sinh vào lịch sử không?
    res = []
    for k, delay in enumerate([0, 0.02, 0.1, 0.3]):
        reset(d)
        A = para(10, f"A{k}")
        d.ok("speak", text=A)
        d.until(lambda s: s["player"] and s["player"]["ready_ms"] > 0, 10)
        d.ok("speak", text="Đoạn B ngắn thôi.")
        time.sleep(delay)
        d.ok("clear_history")
        time.sleep(2.5)
        left = [h["title"][:20] for h in hist(d)]
        res.append((delay, left))
    revived = [r for r in res if any("câu số 0 của đoạn A" in t or t.startswith("Đây là câu") for t in r[1])]
    notes.append(f"clear: {res}")
    # Ca 2: đọc A, chuyển B, xóa A theo id (chưa có trong lịch sử thì xóa không có tác dụng).
    reset(d)
    d.ok("speak", text=para(10, "C2"))
    s = d.until(lambda s: s["player"] and s["player"]["ready_ms"] > 0, 10)
    ida = s["player"]["id"]
    d.ok("speak", text="Đoạn B ngắn thôi.")
    d.ok("delete_history", id=ida)
    time.sleep(2.5)
    ids = [h["id"] for h in hist(d)]
    notes.append(f"delete_history(A) khi đã chuyển sang B: A còn trong lịch sử = {ida in ids}")
    if ida in ids:
        notes.append(bug("xóa bản A xong, A vẫn được lưu lại (keep ghi ngược)"))
    # Ca 3: xóa bản đang đọc giữa lúc tạo.
    reset(d)
    d.ok("speak", text=para(10, "C3"))
    s = d.until(lambda s: s["player"] and s["player"]["ready_ms"] > 0, 10)
    d.ok("delete_history", id=s["player"]["id"])
    time.sleep(2)
    st = d.st
    notes.append(f"xóa bản đang đọc: state={st['state']}, player={st['player']}, lịch sử={len(hist(d))}")
    assert st["state"] == "idle"
    # Ca 4: đọc A, chuyển B, đọc lại A ngay: lịch sử có hai bản A không?
    reset(d)
    A = para(10, "C4")
    d.ok("speak", text=A)
    d.until(lambda s: s["player"] and s["player"]["ready_ms"] > 0, 10)
    d.ok("speak", text="Đoạn B ngắn thôi.")
    d.ok("speak", text=A)
    time.sleep(3)
    d.ok("stop_speak")
    time.sleep(2)
    same = [h for h in hist(d) if h["title"].startswith("Đây là câu số 0 của đoạn C4")]
    notes.append(f"đọc A, B, A: {len(same)} bản A trong lịch sử")
    if len(same) > 1:
        notes.append(bug("đọc A, chuyển B rồi đọc lại A: lịch sử có 2 bản trùng text và giọng"))
    for r in res:
        if r[1]:
            notes.append(bug(f"clear_history rồi A hồi sinh (trễ {r[0]} s): {r[1]}"))
            break
    # Ca 5: chờ xong hẳn chunk 0 (chunks_done >= 1) rồi mới chuyển B và clear/delete/đọc lại A.
    short_head = "Đây là câu mở đầu ngắn. "
    res2 = []
    for k, delay in enumerate([0, 0.05]):
        reset(d)
        A = short_head + para(10, f"M{k}")
        d.ok("speak", text=A)
        d.until(lambda s: s["player"] and s["player"]["ready_ms"] > 3000, 15)
        d.ok("speak", text="Đoạn B ngắn thôi.")
        time.sleep(delay)
        d.ok("clear_history")
        time.sleep(2.5)
        left = [h["title"][:25] for h in hist(d)]
        res2.append((delay, left))
    notes.append(f"clear sau chunk 0: {res2}")
    for dly, left in res2:
        if left:
            notes.append(bug(f"clear_history sau chunk 0 rồi A hồi sinh (trễ {dly} s): {left}"))
            break
    reset(d)
    A = short_head + para(10, "MD")
    d.ok("speak", text=A)
    s = d.until(lambda s: s["player"] and s["player"]["ready_ms"] > 3000, 15)
    ida = s["player"]["id"]
    d.ok("speak", text="Đoạn B ngắn thôi.")
    d.ok("delete_history", id=ida)
    time.sleep(2.5)
    ids = [h["id"] for h in hist(d)]
    notes.append(f"delete_history(A) sau chunk 0: còn={ida in ids}")
    if ida in ids:
        notes.append(bug("xóa bản A sau chunk 0 rồi chuyển B: A vẫn được lưu lại (keep ghi ngược)"))
    reset(d)
    A = short_head + para(10, "M2")
    d.ok("speak", text=A)
    d.until(lambda s: s["player"] and s["player"]["ready_ms"] > 3000, 15)
    d.ok("speak", text="Đoạn B ngắn thôi.")
    d.ok("speak", text=A)
    time.sleep(3)
    d.ok("stop_speak")
    time.sleep(2)
    same2 = [h for h in hist(d) if h["title"].startswith("Đây là câu mở đầu ngắn.")]
    notes.append(f"đọc A, B, A sau chunk 0: {len(same2)} bản")
    if len(same2) > 1:
        notes.append(bug("đọc A (sau chunk 0), chuyển B rồi đọc lại A: lịch sử có 2 bản trùng text và giọng"))
    return " | ".join(notes)


def race_seek_while_synth():
    d = reset(D())
    d.ok("speak", text=para(12, "S"))
    s = d.until(lambda s: s["player"] and s["player"]["ready_ms"] > 500, 10)
    ready = s["player"]["ready_ms"]
    worst = 0
    log = []
    for cmd, kw in [("seek", dict(ms=ready)), ("seek", dict(ms=0)), ("seek", dict(ms=10**9)), ("skip", dict(ms=-5000)),
                    ("skip", dict(ms=5000)), ("seek", dict(ms=2**63 - 1)), ("skip", dict(ms=-(2**63)))]:
        r = d.call(cmd, **kw)
        p = d.st["player"]
        log.append(f"{cmd}{kw}→{r['kind']} pos={p['pos_ms']} ready={p['ready_ms']}")
        assert p["pos_ms"] <= p["ready_ms"], (cmd, kw, p)
        time.sleep(0.15)
    assert alive(d)
    return "; ".join(log[:3]) + f"; … {len(log)} ca không hỏng"


def race_toggle_speak():
    d = reset(D())
    A, B = para(8, "A"), "Bây giờ là đoạn khác hẳn. Chúng ta đọc đoạn thứ hai."
    out = []

    def start_a():
        select(A)
        d.ok("speak", text=A)
        speaking(d)
        time.sleep(0.6)  # chờ note_selection ghi đoạn đang bôi đen
    start_a()
    d.ok("toggle_speak")
    time.sleep(0.3)
    a = d.st["state"]
    out.append(f"cùng đoạn→{a}")
    if a != "idle":
        out.append(bug("đang đọc A, bôi đen vẫn A, bấm phím đọc mà không dừng"))
    d.ok("stop_speak")
    start_a()
    select(B)
    d.ok("toggle_speak")
    time.sleep(0.5)
    p = d.st["player"]
    out.append(f"bôi đen B→{p['title'][:14] if p else None}")
    if not (p and p["title"].startswith("Bây giờ")):
        out.append(bug("đang đọc A, bôi đen B, bấm phím đọc mà không chuyển sang B"))
    tally = {}
    for _ in range(6):
        d.ok("stop_speak")
        start_a()
        with cf.ThreadPoolExecutor(2) as ex:
            list(ex.map(lambda _: d.call("toggle_speak"), range(2)))
        time.sleep(0.6)
        k = d.st["state"]
        tally[k] = tally.get(k, 0) + 1
    out.append(f"2 lệnh toggle_speak cùng lúc (cùng đoạn): {tally}")
    if tally.get("speaking"):
        out.append(bug(f"2 phím đọc đồng thời: {tally.get('speaking')}/6 lần vẫn đang đọc, đáng lẽ dừng"))
    # speak qua CLI trong lúc đang bôi đen B, bấm phím đọc ngay (note_selection chưa kịp ghi).
    tally = {}
    for _ in range(6):
        d.ok("stop_speak")
        time.sleep(0.3)
        select(B)
        d.ok("speak", text=A)
        d.ok("toggle_speak")
        time.sleep(0.6)
        p = d.st["player"]
        k = (d.st["state"], (p or {}).get("title", "")[:10])
        tally[k] = tally.get(k, 0) + 1
    out.append(f"speak(A) từ CLI khi đang bôi đen B, bấm phím ngay: {tally}")
    return " | ".join(out)


def race_dictate_rapid():
    d = reset(D())
    out = []
    tl = []
    d.ok("toggle_dictate")
    d.until(lambda s: s["state"] == "recording", 3)
    p = say(WAV, wait=False)
    time.sleep(3.2)
    out.append(f"mic mở: {capture_streams()} stream")
    d.ok("toggle_dictate")  # dừng câu 1
    t0 = time.time()
    d.ok("toggle_dictate")  # bắt đầu câu 2 ngay
    while time.time() - t0 < 6:
        s = d.st
        tl.append((round(time.time() - t0, 2), s["state"], capture_streams() if len(tl) % 5 == 0 else None))
        if s["state"] == "recording" and time.time() - t0 > 1.5:
            break
        time.sleep(0.1)
    seq = []
    for t, st, c in tl:
        if not seq or seq[-1][0] != st:
            seq.append((st, t))
    out.append(f"sau Stop+Start liền: {seq}")
    p.wait()
    final = d.st["state"]
    out.append(f"cuối: {final}, stream mic: {capture_streams()}")
    if final != "recording":
        out.append(bug("Stop rồi Start liền: câu 2 không được thu (state=" + final + ")"))
    # Dừng câu 2 và xem clipboard (không có tiếng nói câu 2, nên không có chữ mới).
    if final == "recording":
        d.ok("toggle_dictate")
    d.idle(30)
    time.sleep(1)
    n = capture_streams()
    out.append(f"sau khi dừng hẳn: {n} stream mic")
    if n:
        out.append(bug("mic còn mở sau khi dừng"))
    c = clip("clipboard")
    out.append(f"clipboard: {c!r}")
    # Bấm bắt đầu khi câu trước đang nhận dạng: trạng thái có nói dối không?
    d.ok("toggle_dictate")
    d.until(lambda s: s["state"] == "recording", 3)
    p = say(WAV2, wait=False)
    p.wait()
    time.sleep(0.3)
    d.ok("toggle_dictate")
    t0, seq = time.time(), []
    d.ok("toggle_dictate") if False else None
    started = False
    while time.time() - t0 < 12:
        s = d.st
        if s["state"] == "transcribing" and not started:
            d.ok("toggle_dictate")  # bắt đầu câu 3 khi câu 2 đang nhận dạng
            started = True
        c = capture_streams()
        if not seq or seq[-1][0] != (s["state"], c):
            seq.append(((s["state"], c), round(time.time() - t0, 2)))
        if started and s["state"] == "idle" and time.time() - t0 > 3:
            break
        time.sleep(0.05)
    out.append(f"bấm lúc đang nhận dạng, (state, số stream mic): {seq}")
    lie = [x for x in seq if x[0][0] == "idle" and x[0][1] > 0]
    if lie:
        out.append(bug(f"state=idle trong khi mic đang mở: {lie}"))
    if d.st["state"] == "recording" or capture_streams():
        d.ok("toggle_dictate")
    d.idle(30)
    return " | ".join(out)


# ------------------------------------------------------------------ input_
WEIRD = {
    "rong": "",
    "trang": "   \n\t",
    "dau": "*** --- !!!",
    "emoji": "😀🔥🚀🎉",
    "emoji+chu": "😀 Xin chào 🚀",
    "nhat": "日本語のテストです。これは二番目の文です。",
    "a-rap": "مرحبا بالعالم. كيف حالك؟",
    "dieu-khien": "\x00\x01\x07\x1b[31mXin chào\x1b[0m",
    "zero-width": "\u200b\ufeff",
    "khong-dau-cach": "a" * 5000,
    "20KB": para(250, "L"),
}


def input_weird_text():
    d = reset(D())
    res = []
    for name, t in WEIRD.items():
        d.ok("stop_speak")
        d.idle(15)
        err0 = d.st["last_error"]
        t0 = time.time()
        r = d.call("speak", text=t)
        dt = time.time() - t0
        st = "?"
        end = time.time() + 2.5
        while time.time() < end:
            s = d.st
            st = (s["state"], (s["player"] or {}).get("ready_ms"))
            if s["state"] == "speaking" and (s["player"] or {}).get("ready_ms", 0) > 0:
                break
            time.sleep(0.05)
        c0 = d.cpu()
        res.append(f"{name}: {r['kind']}{'(' + r.get('message', '') + ')' if r['kind'] == 'error' else ''} {dt * 1000:.0f} ms → {st}")
        assert alive(d), f"daemon chết với {name}"
    d.ok("stop_speak")
    t0, c0 = time.time(), d.cpu()
    time.sleep(3)
    res.append(f"CPU 3 s sau khi dừng chuỗi 'a'*5000/20KB: {(d.cpu() - c0) / 3 * 100:.0f}%")
    d.ok("clear_history")
    d.idle(30)
    return " | ".join(res)


# ------------------------------------------------------------------ ipc_
def ipc_malformed():
    d = reset(D())
    out = []
    for name, line in [("json sai", b"{khong phai json\n"), ("utf8 sai", b"\xff\xfe\n"), ("rỗng", b"\n"),
                       ("cmd lạ", b'{"cmd":"xoa_het"}\n'), ("thiếu trường", b'{"cmd":"seek"}\n'),
                       ("seek âm", b'{"cmd":"seek","ms":-5}\n'), ("id quá lớn", b'{"cmd":"play","id":99999999999999999999}\n')]:
        try:
            r = d.raw(line, timeout=8)
        except Exception as e:
            r = f"{type(e).__name__}: {e}"
        out.append(f"{name}→{str(r)[:70]}")
        assert alive(d)
    # dòng 5 MB không có newline, rồi dòng 3 MB hợp lệ
    try:
        r = d.raw(b"x" * (5 << 20) + b"\n", timeout=15)
    except Exception as e:
        r = f"{type(e).__name__}: {e}"
    out.append(f"5 MB→{str(r)[:60]}")
    big = b'{"cmd":"speak","text":"' + b"a " * (1 << 20) + b'"}\n'
    t0 = time.time()
    try:
        r = d.raw(big, timeout=15)
    except Exception as e:
        r = f"{type(e).__name__}: {e}"
    out.append(f"speak 2 MB text→{str(r)[:40]} {time.time() - t0:.1f} s")
    d.ok("stop_speak")
    assert d.call("status")["kind"] == "status"
    # kết nối im lặng
    base = threads_fds(d)
    silent = [socket.socket(socket.AF_UNIX) for _ in range(300)]
    for s in silent:
        s.connect(SOCK)
    t0 = time.time()
    d.call("status")
    lat = time.time() - t0
    out.append(f"300 kết nối im lặng: status trễ {lat * 1000:.0f} ms, luồng/fd {threads_fds(d)} (trước {base})")
    # đóng sau ~5 s do read timeout
    silent[0].settimeout(8)
    t0 = time.time()
    try:
        data = silent[0].recv(10)
    except Exception as e:
        data = repr(e)
    out.append(f"kết nối im lặng bị đóng sau {time.time() - t0:.1f} s ({data!r})")
    time.sleep(1.5)
    for s in silent:
        s.close()
    # 500 kết nối song song
    t0 = time.time()
    with cf.ThreadPoolExecutor(100) as ex:
        rs = list(ex.map(lambda _: _safe(d), range(500)))
    ok = sum(1 for r in rs if r == "ok")
    out.append(f"500 status song song: {ok}/500 ok trong {time.time() - t0:.1f} s")
    time.sleep(2)
    after = threads_fds(d)
    out.append(f"sau đó luồng/fd {after}, RSS {d.rss()} MB")
    if after[0] > base[0] + 5 or after[1] > base[1] + 5:
        out.append(bug(f"luồng/fd không trở về mức cũ: {base} → {after}"))
    assert alive(d)
    return " | ".join(out)


def _safe(d):
    try:
        return "ok" if d.call("status")["kind"] == "status" else "sai"
    except Exception as e:
        return type(e).__name__


# ------------------------------------------------------------------ cfg_
def cfg_change_mid_speak():
    d = reset(D())
    out = []
    d.ok("speak", text=para(8, "V"))
    speaking(d)
    time.sleep(0.5)
    d.config(voice="giahuy", speed=1.5)
    time.sleep(0.5)
    out.append(f"đổi giọng+tốc độ giữa chừng: {d.st['state']}, lỗi={d.st['last_error']!r}")
    assert d.st["state"] == "speaking"
    d.ok("stop_speak")
    d.config(voice="maichi", speed=1.0)
    # giọng không tồn tại, cùng số luồng: engine còn
    d.config(voice="khong-ton-tai")
    time.sleep(0.5)
    s = d.st
    out.append(f"voice sai: tts_ready={s['tts_ready']} voice={s['config']['voice']} lỗi={s['last_error'][:50]!r}")
    r = d.call("speak", text="Thử giọng sai.")
    time.sleep(1.5)
    s = d.st
    out.append(f"đọc với giọng sai: {r['kind']} state={s['state']} lỗi={s['last_error'][:60]!r}")
    # giọng sai + đổi luồng: engine bị bỏ
    t0 = time.time()
    d.config(voice="khong-ton-tai", tts_threads=2)
    s = d.until(lambda s: not s["tts_ready"] or time.time() - t0 > 12, 15)
    time.sleep(1)
    s = d.st
    out.append(f"voice sai + tts_threads 4→2: tts_ready={s['tts_ready']} sau {time.time() - t0:.1f} s")
    if not s["tts_ready"]:
        r = d.call("speak", text="Thử lại.")
        out.append(f"đọc khi tts_ready=false: {str(r)[:80]}")
        d.config(voice="maichi", tts_threads=2)
        t0 = time.time()
        try:
            d.until(lambda s: s["tts_ready"], 8)
            out.append(f"đặt lại voice hợp lệ: tts_ready sau {time.time() - t0:.1f} s")
        except AssertionError:
            out.append(bug(f"đổi tts_threads 4→2 làm hỏng TTS vĩnh viễn ({d.st['last_error']})"))
    d.config(**DEFAULT)
    try:
        d.until(lambda s: s["tts_ready"], 5)
    except AssertionError:
        stop_D()  # không để daemon hỏng TTS ảnh hưởng các ca sau
        rm_cfg()
    return " | ".join(out)


def cfg_change_tts_threads():
    """Đổi tts_threads với giọng hoàn toàn hợp lệ: Tts::load gọi ort::init() lần 2 và chết TTS."""
    d = reset(D())
    d.config(voice="maichi", tts_threads=2)
    time.sleep(1.5)
    s = d.st
    r = d.call("speak", text="Thử đọc sau khi đổi số luồng.")
    out = f"tts_ready={s['tts_ready']} lỗi={s['last_error']!r} speak→{r}"
    if not s["tts_ready"]:
        stop_D()
        rm_cfg()
        out += " " + bug(f"đổi tts_threads hợp lệ làm mất TTS: {s['last_error']}")
    return out


def cfg_change_mid_dictate():
    d = reset(D())
    out = []
    d.ok("toggle_dictate")
    d.until(lambda s: s["state"] == "recording", 3)
    p = say(WAV, wait=False)
    time.sleep(1.2)
    d.config(stt_device="cpu")
    p.wait()
    time.sleep(0.4)
    d.ok("toggle_dictate")
    t0 = time.time()
    seen = []
    while time.time() - t0 < 35:
        s = d.st
        k = (s["state"], s["stt_ready"], s["stt_backend"])
        if not seen or seen[-1][0] != k:
            seen.append((k, round(time.time() - t0, 1)))
        if s["state"] == "idle" and s["stt_ready"] and s["stt_backend"].endswith("CPU"):
            break
        time.sleep(0.1)
    out.append(f"diễn biến: {seen}")
    out.append(f"clipboard={clip()[:60]!r}")
    assert d.st["stt_backend"].endswith("CPU"), d.st["stt_backend"]
    return " | ".join(out)


def cfg_missing_models():
    stop_D()
    models = f"{BOX}/data/listenandrepeak/models"
    assert os.path.islink(models)
    real_models = os.readlink(models)
    os.unlink(models)  # chỉ gỡ symlink trong $BOX
    os.mkdir(models)
    d = Daemon(wait=False)
    try:
        t0 = time.time()
        while True:
            try:
                s = d.st
                break
            except Exception:
                if time.time() - t0 > 10 or d.p.poll() is not None:
                    raise AssertionError("daemon không lên: " + d.log()[-300:])
                time.sleep(0.1)
        time.sleep(1)
        out = [f"tts_ready={s['tts_ready']} stt_ready={s['stt_ready']}"]
        r1 = d.call("speak", text="Xin chào.")
        r2 = d.call("toggle_dictate")
        time.sleep(0.5)
        s = d.st
        out.append(f"speak→{r1}; toggle_dictate→{r2['kind']} state={s['state']} lỗi={s['last_error'][:70]!r}")
        out.append(f"set_config→{d.call('set_config', config={**s['config'], 'voice': 'giahuy', 'tts_threads': 2})['kind']}")
        time.sleep(0.5)
        out.append(f"history→{d.call('history')['kind']}")
        assert alive(d), "daemon chết khi thiếu model"
        for _ in range(3):
            d.call("seek", ms=10)
            d.call("resume")
            d.call("toggle_pause")
        assert alive(d)
        out.append(f"RSS {d.rss()} MB, CPU {d.cpu():.1f} s")
        return " | ".join(out)
    finally:
        d.stop()
        shutil.rmtree(models, ignore_errors=True)
        os.symlink(real_models, models)
        rm_cfg()


# ------------------------------------------------------------------ hist_
def _stop_other(d):
    d.stop()


def hist_corrupt_files():
    stop_D()
    d = Daemon()
    try:
        d.ok("speak", text="Một câu thử. Câu thứ hai cũng ngắn.")
        s = d.until(lambda s: s["player"] and s["player"]["complete"], 20)
        id1 = s["player"]["id"]
        d.idle(20)
        d.ok("speak", text="Một đoạn khác để so sánh.")
        d.idle(20)
        time.sleep(1.5)
    finally:
        d.stop()
    files = sorted(os.listdir(HIST))
    out = [f"sau lần 1: {files}"]
    ok_opus = open(f"{HIST}/{id1}.opus", "rb").read()
    meta = open(f"{HIST}/{id1}.json").read()
    import json
    m = json.loads(meta)
    ids = {k: 7000000000000 + i for i, k in enumerate("abcde")}
    open(f"{HIST}/{ids['a']}.opus", "wb").write(ok_opus[: len(ok_opus) // 2])
    open(f"{HIST}/{ids['a']}.json", "w").write(meta)
    open(f"{HIST}/{ids['b']}.opus", "wb").write(ok_opus)
    open(f"{HIST}/{ids['b']}.json", "w").write("{hỏng")
    open(f"{HIST}/{ids['c']}.opus", "wb").write(ok_opus)
    open(f"{HIST}/{ids['d']}.tmp", "wb").write(b"rac")
    open(f"{HIST}/{ids['e']}.opus", "wb").write(ok_opus)
    m0 = dict(m, chunks_done=0, complete=False)
    open(f"{HIST}/{ids['e']}.json", "w").write(json.dumps(m0))
    open(f"{HIST}/ghi-chu.txt", "w").write("file lạ")
    open(f"{HIST}/0.json", "w").write(json.dumps(m))  # id 0 mồ côi json
    d = Daemon()
    try:
        items = hist(d)
        out.append(f"nạp: {[h['id'] for h in items]}")
        out.append(f"file còn lại: {sorted(os.listdir(HIST))}")
        res = {}
        for h in items:
            r = d.call("play", id=h["id"])
            time.sleep(1.2)
            p = d.st["player"]
            res[h["id"] % 1000 if h["id"] >= 7e12 else "thật"] = (r["kind"], p and (p["ready_ms"], p["total_ms"], p["complete"]))
            d.ok("stop_speak")
        out.append(f"play từng bản: {res}")
        e = [h for h in items if h["id"] == ids["e"]]
        if e:
            # bản chunks_done=0 mà audio đã có: đọc tiếp có nhân đôi đoạn 0 không?
            d.ok("play", id=ids["e"])
            s = d.until(lambda s: s["player"] and s["player"]["complete"], 20)
            out.append(f"bản chunks_done=0: tổng {s['player']['total_ms']} ms, gốc {m['ms']} ms")
            if s["player"]["total_ms"] > m["ms"] * 1.4:
                out.append(bug("bản chunks_done=0 có sẵn audio: tạo lại đoạn 0 và nối thêm vào cuối (audio nhân đôi). Chỉ xảy ra với file tạo tay vì save() bỏ qua chunks_done=0"))
        assert alive(d)
        return " | ".join(out)
    finally:
        d.stop()


def hist_readonly_dir():
    stop_D()
    os.makedirs(HIST, exist_ok=True)
    os.chmod(HIST, 0o500)
    d = Daemon()
    out = []
    try:
        d.ok("speak", text="Thử thư mục chỉ đọc.")
        d.idle(20)
        time.sleep(1)
        mode = oct(os.stat(HIST).st_mode & 0o777)
        out.append(f"chmod 0500 trước, sau khi đọc: {mode}, file={os.listdir(HIST)}, lỗi={d.st['last_error'][:60]!r}")
        if mode == "0o700":
            out.append("daemon tự chmod lại 0700 rồi ghi được (history.rs:110); quyền chỉ đọc của người dùng bị ghi đè")
        d.ok("clear_history")
        # Thay thư mục bằng file thường: save phải báo lỗi mà không chết.
        shutil.rmtree(HIST)
        open(HIST, "w").write("không phải thư mục")
        d.ok("speak", text="Thử khi lịch sử là file thường.")
        d.idle(20)
        time.sleep(1)
        s = d.st
        out.append(f"history là file thường: state={s['state']} lỗi={s['last_error'][:60]!r} danh sách={len(hist(d))}")
        assert alive(d)
        d.ok("speak", text="Thử khi lịch sử là file thường.")
        time.sleep(1)
        d.ok("play", id=1) if False else None
        return " | ".join(out)
    finally:
        d.stop()
        if os.path.isfile(HIST):
            os.unlink(HIST)
        elif os.path.isdir(HIST):
            os.chmod(HIST, 0o700)


def hist_kill9_mid_write():
    stop_D()
    d = Daemon()
    try:
        for i in range(4):
            d.ok("speak", text="Đây là câu ngắn. " + para(6, f"K{i}"))
            d.until(lambda s: s["player"] and s["player"]["ready_ms"] > 2500, 15)
        time.sleep(0.2)
    finally:
        d.stop(9)
    out = [f"sau kill -9: {sorted(os.listdir(HIST))}"]
    d = Daemon()
    try:
        items = hist(d)
        out.append(f"nạp lại: {len(items)} bản, file: {len(os.listdir(HIST))}")
        for h in items:
            r = d.call("play", id=h["id"])
            assert r["kind"] == "ok", r
            time.sleep(0.4)
            d.ok("stop_speak")
        d.ok("speak", text="Đọc tiếp sau khi mở lại.")
        d.idle(20)
        tmp = [f for f in os.listdir(HIST) if f.endswith(".tmp")]
        out.append(f".tmp còn lại: {tmp}")
        return " | ".join(out)
    finally:
        d.stop()


def hist_partial_resume():
    d = reset(D())
    A = para(14, "P")
    d.ok("speak", text=A)
    s = d.until(lambda s: s["player"] and s["player"]["ready_ms"] > 3000 and not s["player"]["complete"], 15)
    d.ok("speak", text="Đoạn B ngắn.")
    d.idle(20)
    time.sleep(1.5)
    h = [x for x in hist(d) if x["title"].startswith("Đây là câu số 0 của đoạn P")]
    out = [f"A trong lịch sử: complete={h[0]['complete'] if h else None}, ms={h[0]['ms'] if h else None}"]
    assert h
    d.ok("play", id=h[0]["id"])
    t0 = time.time()
    s = d.until(lambda s: s["player"] and s["player"]["complete"], 40)
    out.append(f"mở lại, tạo tiếp: {time.time() - t0:.1f} s, tổng {s['player']['total_ms']} ms")
    d.ok("stop_speak")
    return " | ".join(out)


def hist_disk_full():
    """Mô phỏng đĩa đầy bằng RLIMIT_FSIZE 40 kB: ghi file lớn hơn thì trả EFBIG."""
    import resource

    stop_D()
    def pre():
        resource.setrlimit(resource.RLIMIT_FSIZE, (40000, 40000))
        signal.signal(signal.SIGXFSZ, signal.SIG_IGN)
    p = subprocess.Popen([LAR, "daemon", "--no-hotkeys"], stderr=subprocess.PIPE, preexec_fn=pre)
    lines = []
    threading.Thread(target=lambda: [lines.append(l) for l in p.stderr], daemon=True).start()
    d = Daemon.__new__(Daemon)
    d.p, d.log_path = p, None
    d.log = lambda: b"".join(lines).decode(errors="replace")
    try:
        d.until(lambda s: s["tts_ready"] and s["stt_ready"], 40)
        d.ok("speak", text=para(10, "FULL"))
        d.until(lambda s: s["player"] and s["player"]["complete"], 30)
        d.ok("speak", text="Đoạn ngắn thay thế.")
        time.sleep(2)
        s = d.st
        files = sorted(os.listdir(HIST)) if os.path.isdir(HIST) else []
        tmps = [f for f in files if f.endswith(".tmp")]
        out = [f"file trong history: {files}", f"lỗi={s['last_error'][:80]!r}", f"danh sách={len(hist(d))}"]
        if tmps:
            out.append(bug(f"ghi lỗi (đĩa đầy) để lại file .tmp dở dang: {tmps}"))
        return " | ".join(out)
    finally:
        d.stop()
        shutil.rmtree(HIST, ignore_errors=True)


# ------------------------------------------------------------------ hw_
def hw_kill_sink():
    d = D()
    reset(d)
    d.ok("stop_speak")
    out = []
    # Diệt cả sink.pid (lar-out) và mic.pid (lar-feed, cũng là Audio/Sink nên WirePlumber fallback sang).
    for pidf in ("sink.pid", "mic.pid"):
        pid = int(open(f"{BOX}/{pidf}").read())
        try:
            os.kill(pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
    time.sleep(0.5)
    d.ok("speak", text=para(6, "H"))
    t0 = time.time()
    s = d.until(lambda s: s["state"] != "speaking" or s["last_error"], 10)
    out.append(f"1 lần đọc khi mất hết loa: sau {time.time() - t0:.1f} s state={s['state']} lỗi={s['last_error'][:50]!r}")
    # Lấp đầy ring (96000 mẫu) bằng nhiều lần seek: mỗi lần flush rồi đẩy thêm 0,5 s.
    d.ok("clear_history")
    d.ok("speak", text=para(6, "H2"))
    for _ in range(8):
        time.sleep(0.25)
        d.ok("skip", ms=0)
    err0 = d.st["last_error"]
    t0 = time.time()
    time.sleep(7)
    s = d.st
    out.append(f"sau 8 lần seek: sau 7 s state={s['state']} lỗi đổi={s['last_error'] != err0}")
    hung = s["state"] == "speaking" and s["last_error"] == err0
    if hung:
        out.append(bug("ring đầy khi mất loa: play_loop quay vô hạn ở Audio::push (n==0), không bao giờ báo Stalled; state kẹt `speaking`"))
    stop_D()  # sink/mic trong sandbox đã chết; dừng daemon để dọn sạch
    return " | ".join(out)


def hw_kill_mic():
    d = reset(D())
    out = []
    d.ok("toggle_dictate")
    d.until(lambda s: s["state"] == "recording", 3)
    say(WAV, wait=False)
    time.sleep(0.5)
    os.kill(int(open(f"{BOX}/mic.pid").read()), signal.SIGKILL)
    t0 = time.time()
    try:
        s = d.until(lambda s: s["state"] != "recording", 8)
        out.append(f"rút mic: state={s['state']} sau {time.time() - t0:.1f} s, mics={s['mics']}")
    except AssertionError:
        out.append(bug("rút mic giữa lúc thu: state vẫn recording sau 8 s"))
    out.append(f"stream mic còn: {capture_streams()}")
    # Bấm lại: ptt có bị lệch không (bắt đầu hay dừng)?
    time.sleep(1)
    if not alive(d):
        return bug(f"daemon chết (mã {d.p.poll()}) sau khi rút mic! log:\n{d.log()[-1200:]}")
    r = d.call("toggle_dictate")
    time.sleep(0.5)
    out.append(f"bấm lại không có mic: {r['kind']} state={d.st['state']} lỗi={d.st['last_error'][:50]!r}")
    if d.st["state"] == "recording":
        out.append(bug("không có mic mà state=recording"))
    assert alive(d)
    stop_D()  # mic trong sandbox đã chết
    return " | ".join(out)


def hw_kill_pipewire():
    d = reset(D())
    d.ok("speak", text=para(4, "W"))
    speaking(d)
    os.kill(int(open(f"{BOX}/pipewire.pid").read()), signal.SIGKILL)
    t0 = time.time()
    try:
        code = d.p.wait(10)
    except subprocess.TimeoutExpired:
        raise AssertionError("daemon không thoát sau 10 s khi PipeWire chết; " + d.log()[-300:])
    return f"daemon thoát mã {code} sau {time.time() - t0:.1f} s; log: {d.log()[-120:]!r}"


# ------------------------------------------------------------------ perf_
def perf_cpu_idle_paused():
    d = reset(D())
    out = []
    time.sleep(1)
    c0 = d.cpu()
    time.sleep(5)
    out.append(f"rảnh: {(d.cpu() - c0) / 5 * 100:.1f}% CPU")
    d.ok("speak", text=para(10, "Q"))
    speaking(d)
    time.sleep(1.5)
    c0 = d.cpu()
    time.sleep(3)
    out.append(f"đang đọc+tạo: {(d.cpu() - c0) / 3 * 100:.0f}% CPU")
    d.ok("toggle_pause")
    time.sleep(0.2)
    s = d.until(lambda s: s["state"] == "idle", 3)
    ready0 = s["player"]["ready_ms"]
    time.sleep(3)  # chờ đoạn đang tạo dở xong
    c0, ready1 = d.cpu(), d.st["player"]["ready_ms"]
    time.sleep(5)
    c1 = (d.cpu() - c0) / 5 * 100
    out.append(f"tạm dừng (sau 3 s): {c1:.1f}% CPU; ready {ready0}→{ready1}→{d.st['player']['ready_ms']} ms")
    if c1 > 5:
        out.append(bug(f"tạm dừng mà CPU {c1:.0f}%"))
    d.ok("stop_speak")
    d.ok("toggle_pause")
    time.sleep(0.1)
    d.ok("toggle_pause")
    time.sleep(3)
    c0 = d.cpu()
    time.sleep(3)
    out.append(f"sau khi dừng lại: {(d.cpu() - c0) / 3 * 100:.1f}% CPU")
    return " | ".join(out)


def _perf_100(first, last):
    d = reset(D())
    rss0, out, t0 = d.rss(), [], time.time()
    marks = []
    n = first
    for n in range(first, last):
        if time.time() - t0 > 33:
            break
        d.ok("speak", text=f"Câu số {n} đây.")
        d.until(lambda s: s["player"] and s["player"]["complete"], 10)
        if n % 10 == 9:
            marks.append((n + 1, d.rss()))
    done = n - first + 1
    dt = time.time() - t0
    items = hist(d)
    out.append(f"{done} câu trong {dt:.0f} s ({dt / done:.2f} s/câu); RSS đầu {rss0} MB, mốc {marks}")
    out.append(f"lịch sử {len(items)} bản; luồng/fd {threads_fds(d)}")
    d.ok("stop_speak")
    time.sleep(3)
    out.append(f"RSS cuối {d.rss()} MB")
    return " | ".join(out)


def perf_100a():
    return _perf_100(0, 100)


def perf_pos_ms_sync():
    import numpy as np
    d = reset(D())
    text = "Đây là một đoạn thử để đo vị trí. Câu thứ hai nối tiếp ở đây."
    d.ok("speak", text=text)
    s = d.until(lambda s: s["player"] and s["player"]["complete"], 20)
    pid, total = s["player"]["id"], s["player"]["total_ms"]
    d.idle(20)
    out = [f"tổng {total} ms"]
    for sp in (0.5, 1.0, 2.0):
        d.config(speed=sp)
        samples = []
        marks = {}

        def go():
            marks["t_cmd"] = time.time()
            d.ok("play", id=pid)

            def sampler():
                end = time.time() + total / 1000 / sp + 1.5
                while time.time() < end:
                    s = d.st
                    samples.append((time.time(), s["player"]["pos_ms"], s["state"]))
                    time.sleep(0.03)
            th = threading.Thread(target=sampler)
            th.start()
            marks["th"] = th
        t_rec = time.time()
        x = record(total / 1000 / sp + 1.8, go)
        marks["th"].join()
        loud = np.nonzero(np.abs(x) > 0.01)[0]
        if not len(loud):
            out.append(f"x{sp}: không thu được tiếng")
            continue
        a_start, a_end = loud[0] / 48000, loud[-1] / 48000
        real = a_end - a_start
        want = total / 1000 / sp
        sp_samples = [(t, p) for t, p, st in samples if st == "speaking"]
        # độ dốc pos theo thời gian thực trong khoảng đang nói
        ts = np.array([t for t, _ in sp_samples])
        ps = np.array([p for _, p in sp_samples])
        mid = (ts > ts[0] + 0.3) & (ts < ts[-1] - 0.3)
        slope = np.polyfit(ts[mid] - ts[0], ps[mid], 1)[0] / 1000 if mid.sum() > 5 else float("nan")
        # pos_ms lúc cmd phát: tiếng thật bắt đầu sau cmd bao lâu
        lag_start = a_start - (marks["t_cmd"] - t_rec)
        out.append(f"x{sp}: audio thật {real:.2f} s (mong đợi {want:.2f}), dốc pos {slope:.2f} (mong đợi {sp}), pos cuối {ps[-1]} ms, tiếng bắt đầu cách lệnh ~{lag_start:.2f} s")
        if abs(real - want) > 0.25 * want:
            out.append(bug(f"x{sp}: độ dài audio thật {real:.2f} s lệch mong đợi {want:.2f} s"))
        if slope == slope and abs(slope - sp) > 0.15 * sp:
            out.append(bug(f"x{sp}: pos_ms chạy {slope:.2f}× thay vì {sp}×"))
        d.idle(20)
    # đổi tốc độ giữa chừng 0.5 → 2.0: pos có lùi không?
    d.config(speed=0.5)
    d.ok("play", id=pid)
    back, last, samples = 0, 0, []
    t0 = time.time()
    switched = False
    while time.time() - t0 < 6:
        s = d.st
        p = s["player"]["pos_ms"]
        samples.append(p)
        if p < last:
            back = max(back, last - p)
        last = p
        if not switched and time.time() - t0 > 1.5:
            d.config(speed=2.0)
            switched = True
        if s["state"] == "idle" and switched:
            break
        time.sleep(0.02)
    out.append(f"đổi 0.5→2.0 giữa chừng: pos lùi tối đa {back} ms")
    if back > 100:
        out.append(bug(f"đổi tốc độ giữa chừng làm pos_ms lùi {back} ms"))
    return " | ".join(out)


def race_copylast_while_recording():
    """Gửi copy_last trong lúc đang thu âm: lệnh bị dictate_one nuốt mất."""
    d = reset(D())
    # Tạo một câu vừa nói trước.
    d.ok("toggle_dictate")
    d.until(lambda s: s["state"] == "recording", 3)
    say(WAV)
    d.ok("toggle_dictate")
    d.idle(30)
    first = clip("clipboard")
    assert first, "cần nhận dạng được câu đầu"
    # Ghi đè clipboard, mở thu âm rồi gọi copy_last ngay khi đang thu.
    select("clipboard-tam", "clipboard")
    d.ok("toggle_dictate")
    d.until(lambda s: s["state"] == "recording", 3)
    d.ok("copy_last")
    time.sleep(0.3)
    got = clip("clipboard")
    d.ok("toggle_dictate")
    d.idle(15)
    out = f"copy_last khi đang recording: clipboard={got!r} (mong đợi {first!r})"
    if got != first:
        out += " " + bug("copy_last trong lúc đang recording bị dictate_one::try_recv nuốt mất")
    return out


def hist_edge_cases():
    """history=false, play id không tồn tại, touch đưa bản cũ lên đầu."""
    d = reset(D())
    d.config(history=False)
    d.ok("speak", text="Không lưu lịch sử.")
    d.idle(15)
    time.sleep(0.5)
    assert hist(d) == [], f"history=false vẫn lưu: {hist(d)}"
    d.config(history=True)
    r = d.call("play", id=999999)
    assert r["kind"] == "error", r
    d.ok("speak", text="Bản thứ nhất.")
    d.idle(15)
    d.ok("speak", text="Bản thứ hai.")
    d.idle(15)
    items = hist(d)
    assert len(items) == 2 and items[0]["title"] == "Bản thứ hai.", items
    # Đọc lại bản thứ nhất -> phải lên đầu danh sách.
    d.ok("speak", text="Bản thứ nhất.")
    d.idle(15)
    items2 = hist(d)
    assert items2[0]["title"] == "Bản thứ nhất.", items2
    return f"history=false ok, play(999999)→{r['message'][:40]!r}, touch lên đầu ok"


CASES = [(f.__name__, f) for f in [
    race_flood_controls, race_dictate_leak, race_clear_resurrect, race_seek_while_synth, race_toggle_speak, race_dictate_rapid,
    race_copylast_while_recording,
    input_weird_text, ipc_malformed,
    cfg_change_mid_speak, cfg_change_tts_threads, cfg_change_mid_dictate, cfg_missing_models,
    hist_corrupt_files, hist_readonly_dir, hist_kill9_mid_write, hist_partial_resume, hist_disk_full, hist_edge_cases,
    hw_kill_sink, hw_kill_mic, hw_kill_pipewire,
    perf_cpu_idle_paused, perf_100a, perf_pos_ms_sync,
]]

if __name__ == "__main__":
    try:
        run(CASES)
    finally:
        if _D is not None:
            try:
                _D.stop()
            except Exception:
                pass
        if BUGS:
            print("TÓM TẮT LỖI:\n- " + "\n- ".join(BUGS))
