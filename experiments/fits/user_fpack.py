"""All lossless fpack modes against fitszip fast / max on the author's 16-bit files (not public). usage: user_fpack.py names.json out.json"""
import os, sys, json, tempfile
from concurrent.futures import ThreadPoolExecutor
from bench_public import ROOT, FQ, fpack, info, run
names = json.load(open(sys.argv[1]))
def one(n):
    p = next(os.path.join(d, n) for d, _, f in os.walk(os.path.join(ROOT, "data", "user")) if n in f); raw = open(p, "rb").read(); r = {"file": names[n], "bytes": len(raw)}
    with tempfile.TemporaryDirectory() as T:
        r["fpack"], _ = fpack(p, raw, info(p), T)
        for k, o in (("fast", []), ("max", ["--max"])):
            z = os.path.join(T, k); r[k] = os.path.getsize(z) if run(FQ, "c", *o, p, z) == 0 else None
    r["best"] = min(r["fpack"], key=r["fpack"].get); return r
with ThreadPoolExecutor(2) as ex: R = list(ex.map(one, [n for n, a in names.items() if a.split("_")[0] in ("light", "dark", "bias", "flat")]))
json.dump(R, open(sys.argv[2], "w"), indent=1); S = lambda f, l=R: sum(map(f, l)); B = lambda r: r["fpack"][r["best"]]
for r in R: print(f"{r['file']:16s} {r['best']:7s} {B(r)/1e6:6.2f} MB  fast {100*(r['fast']/B(r)-1):+.1f} %  max {100*(r['max']/B(r)-1):+.1f} %")
print(f"total fpack {S(B)/1e6:.1f} MB fast {100*(S(lambda r: r['fast'])/S(B)-1):+.1f} % max {100*(S(lambda r: r['max'])/S(B)-1):+.1f} %")
