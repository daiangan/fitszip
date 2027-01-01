"""Measures fpack again (bench_public.fpack) for the three public samples and writes the sizes into every result file that used them.
Only the fpack figures change. usage: fix_fpack.py"""
import os, json, glob, tempfile, contextlib
from concurrent.futures import ThreadPoolExecutor
from bench_public import ROOT, fpack, info, show
RES = os.path.join(ROOT, "experiments", "fits", "results")
def one(a):
    d, f = a; p = os.path.join(ROOT, "data", d, f); raw = open(p, "rb").read()
    try: ref = info(p)
    except Exception: ref = None
    with tempfile.TemporaryDirectory() as T: return a, fpack(p, raw, ref, T)
if __name__ == "__main__":
    J = {p: json.load(open(p)) for s in ("public", "holdout", "holdout2") for p in glob.glob(os.path.join(RES, s + "_v*.json"))}
    sample = lambda p: os.path.basename(p).split("_")[0]
    with ThreadPoolExecutor(3) as ex: N = dict(ex.map(one, sorted({(sample(p), r["file"]) for p, l in J.items() for r in l})))
    for p, l in sorted(J.items()):
        for r in l:
            r["fpack"], r["fpack_failed"] = N[sample(p), r["file"]]; r.pop("best", None)
            if r["fpack"]: r["best"] = min(r["fpack"], key=r["fpack"].get)
        json.dump(l, open(p, "w"), indent=1); B = lambda r: r["fpack"][r["best"]]
        c = [r for r in l if r["fpack"] and r["fast"] and r["max"]]; s = lambda k: sum(r[k] for r in c); b = sum(map(B, c))
        last = f"{len(l)} files, {len(c)} comparable, fpack {b/1e6:.1f} MB, fast {100*(s('fast')/b-1):+.1f}% max {100*(s('max')/b-1):+.1f}%, losses {sum(r['fast'] > B(r) for r in c)} {sum(r['max'] > B(r) for r in c)}"
        with open(p[:-5] + ".txt", "w", encoding="utf-8") as f, contextlib.redirect_stdout(f):
            for r in l: show(r)
            print(last)
        print(os.path.basename(p), last, flush=True)
