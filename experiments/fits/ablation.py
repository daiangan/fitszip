"""What each part contributes: builds copies of the encoder with one idea switched off and measures them (fast level).
The decoder is never changed, and the program checks every round trip. usage: ablation.py out.json"""
import sys, os, json, glob, shutil, subprocess, tempfile
from concurrent.futures import ThreadPoolExecutor
ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..")); W = os.path.join(ROOT, "target", "ablation")
H, I, L, FA, FL = ("src/hdu.rs", "src/int16.rs", "src/lattice.rs", "src/fast.rs", "src/float.rs")
LAT = (L, "    const EXC_BITS: f64 = 32.0;\n", "    const EXC_BITS: f64 = 32.0; if vals.len() > 0 { return (1, 0); }\n")
EXACT = (L, "if exc > 0.01 * n { continue; }", "if exc > 0.0 { continue; }")
HOLES = (I, "fn find_holes(d: &[u16]) -> Vec<u16> {\n", "fn find_holes(d: &[u16]) -> Vec<u16> { if d.len() > 0 { return Vec::new(); }\n")
V = {"full": [], "no lattice": [LAT], "lattice without exceptions": [EXACT], "no holes": [HOLES], "no lattice, no holes": [LAT, HOLES],
    "no mosaic split": [(H, "if w % 2 != 0 || h % 2 != 0 || w < 16 || h < 16 { return false; }", "if w > 0 { return false; }")],
    "no mask": [(H, "(Vec<u64>, usize) {\n", "(Vec<u64>, usize) { if es > 0 { return (Vec::new(), 0); }\n")],
    "no palette": [(H, "-> Option<Vec<u8>> {\n    let n = px.len() / es; let max", "-> Option<Vec<u8>> {\n    if es > 0 { return None; } let n = px.len() / es; let max")],
    "no scaled integers": [(H, "    let (e, base, k) = scaled(", "    if es > 0 { return None; } let (e, base, k) = scaled(")],
    "no integer conversions": [(H, "    let (e, base, k) = scaled(", "    if es > 0 { return None; } let (e, base, k) = scaled("), (H, "-> Option<Vec<u8>> {\n    let n = px.len() / es; let max", "-> Option<Vec<u8>> {\n    if es > 0 { return None; } let n = px.len() / es; let max")],
    "no cross-plane prediction": [(FL, "if !prev.is_empty() {", "if false {")],
    "least squares instead of L1": [(FA, "for _ in 0..8 {", "for _ in 0..1 {"), (FL, "for _ in 0..6 {\n", "for _ in 0..1 {\n")],
    "fixed predictor (W+N)/2": [(FA, "    if w < 12 || h < 8 { return out; }", "    out[0] = 32768; out[5] = 32768; if w > 0 { return out; }"),
        (FL, "    let n = tgt.len();\n    let row", "    if stride > 0 { return None; }\n    let n = tgt.len();\n    let row"), (FL, "w: vec![0.0; 25], lev: [0.0; NLEV - 1] };", "w: vec![0.0; 25], lev: [0.0; NLEV - 1] }; pr.w[23] = 0.5; pr.w[17] = 0.5;")],
    "no zlib alternative": [(H, "* 0.97 < o.len()", "* 1e9 < o.len()")]}
def build(name, patches):
    d = os.path.join(W, "src_copy"); shutil.rmtree(d, ignore_errors=True); os.makedirs(d)
    shutil.copytree(os.path.join(ROOT, "src"), os.path.join(d, "src")); shutil.copytree(os.path.join(ROOT, "experiments", "rust"), os.path.join(d, "experiments", "rust"))
    for f in ("Cargo.toml", "Cargo.lock", "README.md"): shutil.copy(os.path.join(ROOT, f), d)
    for f, a, b in patches:
        p = os.path.join(d, f); s = open(p, encoding="utf-8", newline="").read(); assert s.count(a) == 1, (name, a, s.count(a)); open(p, "w", encoding="utf-8", newline="").write(s.replace(a, b))
    subprocess.run(["cargo", "build", "--release", "-q", "--target-dir", os.path.join(W, "t")], cwd=d, check=True, capture_output=True)
    e = os.path.join(W, f"v{list(V).index(name)}.exe"); shutil.copy(os.path.join(W, "t", "release", "fitszip.exe"), e); return e
def size(a):
    e, p = a
    with tempfile.TemporaryDirectory() as T:
        z = os.path.join(T, "o"); r = subprocess.run([e, "c", p, z], capture_output=True, text=True); return os.path.getsize(z) if r.returncode == 0 and "roundtrip OK" in r.stdout else None
if __name__ == "__main__":
    E = {n: build(n, p) for n, p in V.items()}; print("built", len(E), flush=True)
    fs = [f"{s}/{r['file']}" for s in ("public", "holdout", "holdout2") for r in json.load(open(os.path.join(ROOT, f"experiments/fits/results/{s}_v07.json"))) if r["fpack"] and r["fast"]]
    R = {f: {} for f in fs}
    with ThreadPoolExecutor(2) as ex:
        for n, e in E.items():
            for f, s in zip(fs, ex.map(size, [(e, os.path.join(ROOT, "data", f)) for f in fs])): R[f][n] = s
            json.dump(R, open(sys.argv[1], "w"), indent=1); ok = [f for f in fs if R[f][n]]
            print(f"{n:30s} {100*(sum(R[f][n] for f in ok)/sum(R[f]['full'] for f in ok)-1):+.2f} %  files changed by more than 0.1 %: {sum(abs(R[f][n]/R[f]['full']-1) > .001 for f in ok)}, failed {len(fs)-len(ok)}", flush=True)
