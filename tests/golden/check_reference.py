"""Runs docs/reference_decoder.py on every file of this folder. usage: check_reference.py"""
import os, sys, glob, hashlib, time
from concurrent.futures import ProcessPoolExecutor
D = os.path.dirname(os.path.abspath(__file__)); sys.path.insert(0, os.path.join(D, "..", "..", "docs"))
def one(p):
    from reference_decoder import decompress
    t = time.time()
    try: return p, hashlib.sha256(decompress(open(p, "rb").read())).hexdigest(), time.time() - t
    except Exception as e: return p, f"{type(e).__name__}: {e}", time.time() - t
if __name__ == "__main__":
    want = dict(l.split()[::-1] for l in open(os.path.join(D, "SHA256SUMS"))); bad = 0; fs = sorted(glob.glob(os.path.join(D, "*.fzip")))
    with ProcessPoolExecutor(4) as ex:
        for p, h, t in ex.map(one, fs):
            n = os.path.basename(p)[:-5]
            if h != want[n.replace("_max_", "_", 1).split("_", 1)[1]]: bad += 1; print("FAILED", n, h, f"{t:.0f}s")
    print(len(fs), "files,", bad, "failed"); sys.exit(bad > 0)
