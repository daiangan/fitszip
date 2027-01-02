"""Stacks and edited images of the author with the current program: size at both levels, round trip checked with SHA-256. usage: user_savings.py"""
import hashlib, json, os, subprocess, tempfile
D = os.path.dirname(os.path.abspath(__file__)); ROOT = os.path.join(D, "..", ".."); EXE = os.path.join(ROOT, "target", "release", "fitszip.exe")
NAMES = json.load(open(os.path.join(ROOT, "local", "user_file_names.json"), encoding="utf-8"))  # private: real names of the files
FPACK = {os.path.basename(r["file"]): min(m["bytes"] for m in r["m"].values() if m["file_ok"]) for r in json.load(open(os.path.join(D, "results", "fpack_real_float.json")))}
def sha(p):
    h = hashlib.sha256()
    with open(p, "rb") as f:
        while b := f.read(1 << 24): h.update(b)
    return h.digest()
paths = {}
for d, _, fs in os.walk(os.path.join(ROOT, "data", "user")):
    for f in fs: paths[f] = os.path.join(d, f)
out = []
with tempfile.TemporaryDirectory(dir=os.path.join(ROOT, "target")) as t:
    z, b = os.path.join(t, "a.fzip"), os.path.join(t, "a.fits")
    for alias in sorted(FPACK):
        real = next((k if v == alias else v) for k, v in NAMES.items() if alias in (k, v)); p = paths[os.path.basename(real)]
        r = {"file": alias, "bytes": os.path.getsize(p), "fpack": FPACK[alias]}; h = sha(p)
        for lvl in ("fast", "max"):
            for q in (z, b):
                if os.path.exists(q): os.remove(q)
            subprocess.run([EXE, "c", *(["--max"] if lvl == "max" else []), p, z], check=True, capture_output=True)
            subprocess.run([EXE, "d", z, b], check=True, capture_output=True); assert sha(b) == h, alias
            r[lvl] = os.path.getsize(z)
        out.append(r); print(r, f"{100*(1-r['fpack']/r['bytes']):.1f} {100*(1-r['fast']/r['bytes']):.1f} {100*(1-r['max']/r['bytes']):.1f}", flush=True)
json.dump(out, open(os.path.join(D, "results", "user_float_v12.json"), "w"), indent=1)
