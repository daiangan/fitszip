"""Re-measures fitsq on a sample whose fpack sizes are already known (fpack does not change between versions).
usage: remeasure.py old.json data_dir out.json   (writes out.json and out.txt; round trips through files, byte for byte)"""
import sys, os, json, tempfile, contextlib
from concurrent.futures import ThreadPoolExecutor
from bench_public import run, show, FQ
old, d, out = sys.argv[1:4]
def one(r):
    p = os.path.join(d, r["file"]); raw = open(p, "rb").read()
    with tempfile.TemporaryDirectory() as T:
        for name, op in (("fast", []), ("max", ["--max"])):
            z, u = os.path.join(T, name), os.path.join(T, name + ".fits")
            ok = run(FQ, "c", *op, p, z) == 0 and run(FQ, "d", z, u) == 0 and open(u, "rb").read() == raw
            r[name] = os.path.getsize(z) if ok else None
    return r
with ThreadPoolExecutor(3) as ex: R = list(ex.map(one, json.load(open(old))))
json.dump(R, open(out, "w"), indent=1)
c = [r for r in R if r["fpack"] and r["fast"] and r["max"]]; s = lambda f: sum(map(f, c)); B = lambda r: r["fpack"][r["best"]]
with open(out[:-5] + ".txt", "w", encoding="utf-8") as f, contextlib.redirect_stdout(f):
    for r in R: show(r)
    print(f"{len(R)} files, {len(c)} comparable, fast {100*(s(lambda r: r['fast'])/s(B)-1):+.1f}% max {100*(s(lambda r: r['max'])/s(B)-1):+.1f}%, losses {sum(r['fast'] > B(r) for r in c)} {sum(r['max'] > B(r) for r in c)}")
print(open(out[:-5] + ".txt", encoding="utf-8").read().splitlines()[-1], "round trips", all(r["fast"] and r["max"] for r in R), flush=True)
