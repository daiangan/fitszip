"""Writes every number, table and plot of the paper (generated/*.tex) from experiments/fits/results. usage: make_tables.py"""
import json, os, re, statistics as st
D = os.path.dirname(os.path.abspath(__file__)); RES = os.path.join(D, "..", "experiments", "fits", "results"); OUT = os.path.join(D, "generated")
load = lambda n: json.load(open(os.path.join(RES, n), encoding="utf-8"))
def put(n, s, ext=".tex"): open(os.path.join(OUT, n + ext), "w", encoding="utf-8", newline="\n").write(s)
B = lambda r: r["fpack"][r["best"]]
S = {s: [r for r in load(f) if r["fpack"] and r["fast"] and r["max"] and r["kind"] != "?"] for s, f in (("1", "public_v07.json"), ("2", "holdout_v07.json"), ("3f", "holdout2_v07_frozen.json"), ("3", "holdout2_v07.json"))}
for s, l in S.items():
    for r in l: r["id"] = {"1": "public", "2": "holdout", "3": "holdout2", "3f": "holdout2"}[s] + "/" + r["file"]
A = S["1"] + S["2"] + S["3"]
pc = lambda a, b, d=1: f"${100*(a/b-1):+.{d}f}$"
tot = lambda l, k: sum(k(r) if callable(k) else r[k] for r in l)
M = {}
num = lambda a, b: f"{abs(100*(a/b-1)):.1f}"
def row(name, l):
    g = lambda k: [r[k] / B(r) for r in l]
    return f"{name} & {len(l)} & {tot(l,'bytes')/1e6:.1f} & {tot(l,B)/1e6:.1f} & {pc(tot(l,'fast'),tot(l,B))} & {pc(tot(l,'max'),tot(l,B))} & {pc(st.median(g('fast')),1)} & {pc(st.median(g('max')),1)} & {sum(x>1 for x in g('fast'))} / {sum(x>1 for x in g('max'))} \\\\\n"
put("samples", row("1 (design)", S["1"]) + row("2 (design)", S["2"]) + row("3 (frozen code)", S["3f"]) + row("3 (final code)", S["3"]) + "\\midrule\n" + row("All, final code", A))
bp = lambda r: r["kind"].split()[0]
T = [("8-bit integer", "8"), ("16-bit integer", "16"), ("32-bit integer", "32"), ("64-bit integer", "64"), ("32-bit float", "-32"), ("64-bit float", "-64")]
put("types", "".join(row(n, l) for n, k in T if (l := [r for r in A if bp(r) == k])))
# which fpack mode wins
W = {}
for r in A: W[r["best"]] = W.get(r["best"], 0) + 1
N = {"rice": "Rice", "ricew": "Rice, whole image", "hcomp": "Hcompress", "hcompw": "Hcompress, whole image", "g1": "GZIP\\_1", "g2": "GZIP\\_2", "g2w": "GZIP\\_2, whole image"}
put("modes", "".join(f"{N[k]} & {sum(k in r['fpack'] for r in A)} & {W.get(k,0)} \\\\\n" for k in N))
# other compressors
if os.path.exists(os.path.join(RES, "others.json")):
    O = load("others.json"); R = {r["id"]: r for r in A}; t = ""
    for c in ("zstd 19", "xz 6", "bzip2 9", "pcodec 8", "JPEG-LS", "JPEG XL e7"):
        l = [f for f in R if f in O and O[f].get(c)]; x = lambda k: sum(k(f) for f in l); b = x(lambda f: O[f][c])
        t += f"{c} & {len(l)} & {pc(b, x(lambda f: B(R[f])))} & {pc(x(lambda f: R[f]['fast']), b)} & {pc(x(lambda f: R[f]['max']), b)} & {sum(R[f]['fast'] > O[f][c] for f in l)} / {sum(R[f]['max'] > O[f][c] for f in l)} \\\\\n"
    put("others", t)
    C = ("zstd 19", "xz 6", "bzip2 9", "pcodec 8", "JPEG-LS", "JPEG XL e7"); best = {f: min(O[f][c] for c in C if O[f].get(c)) for f in R}
    for k, t in (("fast", "Fast"), ("max", "Max")):
        M["Six" + t] = num(sum(R[f][k] for f in R), sum(best.values())); M["SixLoss" + t] = sum(R[f][k] > best[f] for f in R)
        w = [f for f in R if R[f][k] > 1.05 * best[f]]; M["SixLossBig" + t] = len(w)
        I = [f for f in R if bp(R[f]) == "16"]; M["SixInt" + t] = num(sum(R[f][k] for f in I), sum(best[f] for f in I))
if os.path.exists(os.path.join(RES, "ablation.json")):
    X = load("ablation.json"); t = []
    NAME = {"no lattice": "no common factor", "lattice without exceptions": "exact common factor only", "no holes": "unused codes kept", "no lattice, no holes": "no common factor, unused codes kept", "no palette": "no table of values",
        "no integer conversions": "no scaled integers, no table of values", "least squares instead of L1": "least squares instead of $L_1$", "fixed predictor (W+N)/2": "mean of two neighbours as predictor", "no zlib alternative": "no deflate fallback"}
    for n in next(iter(X.values())):
        if n == "full": continue
        l = [f for f in X if X[f].get(n) and X[f].get("full")]; g = [X[f][n] / X[f]["full"] for f in l]; w = max(l, key=lambda f: X[f][n] / X[f]["full"])
        t.append((sum(X[f][n] for f in l) / sum(X[f]["full"] for f in l), f"{NAME.get(n, n)[0].upper()+NAME.get(n, n)[1:]} & {pc(sum(X[f][n] for f in l), sum(X[f]['full'] for f in l), 2)} & {sum(x > 1.001 for x in g)} & {sum(x < .999 for x in g)} & {pc(max(g),1)} \\\\\n"))
    put("ablation", "".join(r for _, r in sorted(t, reverse=True)))
# one point per file, sorted by gain
for n, k in (("ints", lambda r: int(bp(r)) > 0), ("floats", lambda r: int(bp(r)) < 0)):
    l = sorted((r for r in A if k(r)), key=lambda r: r["fast"] / B(r))
    for m in ("fast", "max"): put(f"plot_{n}_{m}", "".join(f"{i+1} {100*(r[m]/B(r)-1):.2f}\n" for i, r in enumerate(l)), ".dat")
f3, a = S["3f"], A
M.update(NFiles=len(a), FastAll=num(tot(a, "fast"), tot(a, B)), MaxAll=num(tot(a, "max"), tot(a, B)), FastFrozen=num(tot(f3, "fast"), tot(f3, B)), MaxFrozen=num(tot(f3, "max"), tot(f3, B)), NFrozen=len(f3),
    LossFrozenFast=sum(r["fast"] > B(r) for r in f3), LossFrozenMax=sum(r["max"] > B(r) for r in f3), LossFast=sum(r["fast"] > B(r) for r in a), LossMax=sum(r["max"] > B(r) for r in a),
    WorstFast=pc(max(r["fast"] / B(r) for r in a), 1), BestFast=pc(min(r["fast"] / B(r) for r in a), 1))
rc = [r for r in a if "rice" in r["fpack"]]; M.update(NRice=len(rc), RiceDefault=num(tot(rc, "fast"), tot(rc, lambda r: r["fpack"]["rice"])))
# space saved against the uncompressed file
sv = lambda l, k: f"{100*(1-tot(l,k)/tot(l,'bytes')):.1f}"
G = lambda l, k="fast": sorted(100 * (1 - r[k] / r["bytes"]) for r in l)
def srow(name, l): g = G(l); return f"{name} & {len(l)} & {tot(l,'bytes')/1e6:.1f} & {tot(l,'fast')/1e6:.1f} & {sv(l,B)} & {sv(l,'fast')} & {sv(l,'max')} & {st.median(g):.1f} & {g[0]:.1f} to {g[-1]:.1f} \\\\\n"
put("savings", "".join(srow(n, l) for n, k in T if (l := [r for r in A if bp(r) == k])) + "\\midrule\n" + srow("All", A))
l = sorted(A, key=lambda r: r["fast"] / r["bytes"], reverse=True)
for m, k in (("fast", lambda r: r["fast"]), ("fpack", B)): put(f"plot_saved_{m}", "".join(f"{i+1} {100*(1-k(r)/r['bytes']):.2f}\n" for i, r in enumerate(l)), ".dat")
g = G(A); q = st.quantiles(g, n=4)
M.update(SavedFast=sv(A, "fast"), SavedMax=sv(A, "max"), SavedFpack=sv(A, B), SavedMedian=f"{st.median(g):.1f}", SavedMin=f"{g[0]:.0f}", SavedMaxFile=f"{g[-1]:.1f}", SavedQa=f"{q[0]:.0f}", SavedQb=f"{q[2]:.0f}",
    SavedFrozenFast=sv(f3, "fast"), SavedFrozenMax=sv(f3, "max"), TeraFast=f"{round(10*(100-float(sv(A,'fast'))), -1):.0f}")
# one night of the author's camera (frames of 23.4 MB): mean size of the measured frames times a typical number of them
U = [r for r in load("user16_v10.json") if r["bytes"] == 23397120]; night = ""; s = [0] * 4
for n, k, c in (("Light", "light", 100), ("Dark", "dark", 30), ("Flat", "flat", 30), ("Bias", "bias", 50)):
    l = [r for r in U if r["file"].startswith(k)]; z = [c * tot(l, x) / len(l) / 1e9 for x in ("bytes", B, "fast", "max")]; s = [a + b for a, b in zip(s, z)]
    night += f"{n} & {len(l)} & {c} & " + " & ".join(f"{x:.2f}" for x in z) + f" & {100*(1-z[2]/z[0]):.1f} \\\\\n"
put("night", night + f"\\midrule\nTotal & {len(U)} & 210 & " + " & ".join(f"{x:.2f}" for x in s) + f" & {100*(1-s[2]/s[0]):.1f} \\\\\n")
M.update(NightOriginal=f"{s[0]:.1f}", NightFast=f"{s[2]:.1f}", NightSaved=f"{100*(1-s[2]/s[0]):.0f}")
X = load("user_float_v12.json")
for n, k in (("Stack", "stack"), ("Final", "final")): g = G([r for r in X if r["file"].startswith(k)]); M[f"N{n}"] = len(g); M[n + "Lo"] = f"{g[0]:.0f}"; M[n + "Hi"] = f"{g[-1]:.0f}"
v = []
for l in open(os.path.join(RES, "speed_v10.txt")):
    m = re.match(r"(.{28}) +([\d.]+) MB +([\d.]+)% +comp +([\d.]+)s.*decomp +([\d.]+)s", l)
    if m: v.append(f"{m[1].strip().replace('--max', '-{}-max')} & {m[2]} & {m[3]} & {float(m[4]):.1f} & {float(m[5]):.1f} \\\\\n")
put("speed", "".join(v))
put("numbers", "".join(f"\\newcommand{{\\{k}}}{{{v}}}\n" for k, v in M.items()))
if __name__ == "__main__":
    for n in ("numbers", "savings", "night", "samples", "types", "modes", "others", "ablation"):
        p = os.path.join(OUT, n + ".tex"); print(f"--- {n}\n" + (open(p).read() if os.path.exists(p) else "missing"))
    for r in sorted(a, key=lambda r: -r["fast"] / B(r))[:14]: print(f"{r['id']:36s} {r['kind'][:20]:20s} {r['best']:7s} {100*(r['fast']/B(r)-1):+.1f} {100*(r['max']/B(r)-1):+.1f}")
