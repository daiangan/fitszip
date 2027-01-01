"""Real fpack/funpack (CFITSIO) vs the real fitsq binary on whole files. Works on temporary copies only.
Usage: bench_fpack.py out.json file...   (3 files at a time; times are therefore only indicative)"""
import sys, os, json, gzip, hashlib, subprocess, tempfile, time
from concurrent.futures import ThreadPoolExecutor
from astropy.io import fits
ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
FP, FU = (os.path.join(ROOT, "tools", n + ".exe") for n in ("fpack", "funpack"))
FQ = os.path.join(ROOT, "target", "release", "fitszip.exe")
INT = {"rice(default)": ["-r"], "hcomp": ["-h"], "gzip1": ["-g1"], "gzip2": ["-g2"], "gzip2 whole": ["-g2", "-w"]}
FLT = {"gzip1": ["-g1", "-q", "0"], "gzip2": ["-g2", "-q", "0"], "gzip2 whole": ["-g2", "-w", "-q", "0"]}
sha = lambda b: hashlib.sha256(b).hexdigest()
def data_unit(path, raw):
    with fits.open(path, memmap=True) as h:
        i = [k for k, x in enumerate(h) if x.header["NAXIS"] >= 2][0]
        info = h[i].fileinfo(); hd = h[i].header
        n = abs(hd["BITPIX"]) // 8
        for k in range(hd["NAXIS"]): n *= hd[f"NAXIS{k+1}"]
        return raw[info["datLoc"]:info["datLoc"] + n], hd["BITPIX"], n
def run(cmd):
    t = time.time(); r = subprocess.run(cmd, capture_output=True, text=True)
    return time.time() - t, r.returncode, (r.stdout + r.stderr).strip()[-150:]
def one(p):
    with tempfile.TemporaryDirectory() as T:
        src = os.path.join(T, "in.fits"); raw = open(p, "rb").read()
        if raw[:2] == b"\x1f\x8b": raw = gzip.decompress(raw)
        open(src, "wb").write(raw)
        d0, bp, n = data_unit(src, raw); npx = n * 8 // abs(bp); h0, s0 = sha(d0), sha(raw); size = len(raw); del raw, d0
        r = {"file": os.path.relpath(p, os.path.join(ROOT, "data")).replace("\\", "/"), "bytes": size, "pixels": npx, "m": {}}
        for name, opt in (INT if bp > 0 else FLT).items():
            z, u = os.path.join(T, "o.fz"), os.path.join(T, "u.fits")
            tc, rc, msg = run([FP, *opt, "-C", "-O", z, src])
            if rc or not os.path.exists(z): r["m"][name] = {"error": f"rc={rc} {msg}"}; continue
            td, rc, msg = run([FU, "-C", "-O", u, z])
            m = {"bytes": os.path.getsize(z), "bpp": round(os.path.getsize(z) * 8 / npx, 3), "tc": round(tc, 2), "td": round(td, 2)}
            if rc or not os.path.exists(u): m["error"] = f"funpack rc={rc} {msg}"
            else:
                b = open(u, "rb").read(); m["pixels_ok"] = sha(data_unit(u, b)[0]) == h0; m["file_ok"] = sha(b) == s0; del b; os.remove(u)
            os.remove(z); r["m"][name] = m
        z, u = os.path.join(T, "o.fq"), os.path.join(T, "u.fits")
        run([FQ, "c", src, z]); run([FQ, "d", z, u])
        r["fitsq"] = {"bytes": os.path.getsize(z), "bpp": round(os.path.getsize(z) * 8 / npx, 3), "file_ok": sha(open(u, "rb").read()) == s0}
        ok = {k: v["bytes"] for k, v in r["m"].items() if v.get("pixels_ok")}
        r["best"] = min(ok, key=ok.get) if ok else None
        if ok: r["vs_best_%"] = round(100 * (r["fitsq"]["bytes"] / ok[r["best"]] - 1), 1)
        return r
rows = []
with ThreadPoolExecutor(3 if max(map(os.path.getsize, sys.argv[2:])) < 1e8 else 2) as ex:
    for r in ex.map(one, sys.argv[2:]):
        rows.append(r); json.dump(rows, open(sys.argv[1], "w"), indent=1)
        print(r["file"][:44], {k: v.get("bpp", v.get("error")) for k, v in r["m"].items()}, "px_ok", [v.get("pixels_ok") for v in r["m"].values()], "file_ok", [v.get("file_ok") for v in r["m"].values()], "| fitsq", r["fitsq"]["bpp"], r["fitsq"]["file_ok"], "| vs", r["best"], r.get("vs_best_%"), flush=True)
