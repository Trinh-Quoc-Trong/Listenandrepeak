"""Chấm kết quả của `examples/bench.rs`.  uv run --with jiwer --with num2words bench/bao_cao.py <thư mục kết quả>"""
import glob, json, os, sys, unicodedata, re
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from score import norm, score
import jiwer

D = sys.argv[1]
q = lambda v, p: sorted(v)[min(len(v) - 1, int(len(v) * p))]
glue = lambda s: re.sub(r"[\W_]", "", unicodedata.normalize("NFC", s).lower())

for f in sorted(glob.glob(f"{D}/stt-*.json")):
    rows = json.load(open(f))
    for s in dict.fromkeys(r["set"] for r in rows):
        x = [r for r in rows if r["set"] == s]
        print(f"{os.path.basename(f)[:-5]:10s} {s:10s}", score(x, s), "| 1 s audio mất", round(1000 * sum(r["ms"] for r in x) / 1000 / sum(r["dur"] for r in x), 1), "ms")

for f in sorted(glob.glob(f"{D}/tts-*.json")):
    rows = json.load(open(f))
    first, rtf = [r["first_ms"] for r in rows], [r["rtf"] for r in rows]
    print(f"\n{os.path.basename(f)[:-5]}: {len(rows)} câu, tiếng đầu p50 {q(first, .5):.0f} p95 {q(first, .95):.0f} ms, RTF p50 {q(rtf, .5):.2f}")
    got = []
    for j, name in enumerate(("Cohere 2B", "Cohere Nano")):
        wer = jiwer.wer([norm(r["ref"], "vi") for r in rows], [norm(r["hyp"][j], "vi") for r in rows])
        ok = {(i, w): glue(w) in glue(r["hyp"][j]) for i, r in enumerate(rows) for w in r["en"]}
        got.append(ok)
        print(f"  {name}: WER nghe lại {100 * wer:.1f}%, thuật ngữ Anh nghe lại đúng {sum(ok.values())}/{len(ok)} = {100 * sum(ok.values()) / len(ok):.1f}%")
    both = [k for k in got[0] if not got[0][k] and not got[1][k]]
    print(f"  ít nhất một model nghe đúng: {len(got[0]) - len(both)}/{len(got[0])}. Cả hai nghe sai:", [(w, rows[i]["hyp"][0]) for i, w in both])
