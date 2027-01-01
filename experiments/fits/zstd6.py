"""Plain Zstandard level 6 on whole files vs fitsq v0.4 sizes."""
import glob, os, imagecodecs
from concurrent.futures import ThreadPoolExecutor
fq = {l.split(" ", 2)[2].strip(): int(l.split(" ", 2)[1]) for l in open("experiments/fits/results/v04_roundtrip.txt")}
def one(f):
    b = open(f, "rb").read(); return f, len(b), len(imagecodecs.zstd_encode(b, level=6)), fq[f]
fs = [f for f in fq if f.startswith("data/user/")]
with ThreadPoolExecutor(3) as ex: R = list(ex.map(one, fs))
for g in ("lights", "darks", "flats", "biases", "stacks", "final_images", ""):
    S = [r for r in R if f"data/user/{g}" in r[0]]; a, z, q = (sum(r[i] for r in S) for i in (1, 2, 3))
    print(f"{g or 'TOTAL':13s} n={len(S)} raw {a/1e6:.0f} zstd6 {z/1e6:.0f} fitsq {q/1e6:.0f} MB  {100*(q/z-1):+.1f} %")
