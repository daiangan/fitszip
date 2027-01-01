"""fitsq v0.5 (results/v05_roundtrip16.txt) vs v0.4 and vs the best real fpack."""
import json
R = "experiments/fits/results/"
rd = lambda f: {l.split(" ", 2)[2].strip(): int(l.split(" ", 2)[1]) for l in open(R + f) if l.startswith("OK")}
a, b = rd("v04_roundtrip.txt"), rd("v05_roundtrip16.txt")
fp = {"data/" + r["file"]: r for r in json.load(open(R + "fpack_real16.json"))}
T = [0, 0, 0]
for f in sorted(b, key=lambda f: list(a).index(f)):
    r = fp[f]; z = r["m"][r["best"]]["bytes"]; n = r["pixels"]
    print(f"{f[5:].replace('user/','')[:30]:31s} v0.4 {a[f]*8/n:.3f} v0.5 {b[f]*8/n:.3f} {100*(b[f]/a[f]-1):+.1f}% | fpack {z*8/n:.3f} {100*(b[f]/z-1):+.1f}%")
    if "user" in f: T = [x + y for x, y in zip(T, (a[f], b[f], z))]
print(len(b), "files; user totals MB v0.4/v0.5/fpack", [round(x/1e6, 1) for x in T], f"{100*(T[1]/T[0]-1):+.1f}% {100*(T[1]/T[2]-1):+.1f}%")
