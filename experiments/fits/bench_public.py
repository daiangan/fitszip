"""Every file of data/public: best real fpack mode vs fitsq fast / max. All round trips verified:
fitsq byte for byte; fpack by comparing the raw data of every image HDU. usage: bench_public.py out.json [files]"""
import sys, os, json, glob, subprocess, tempfile, warnings; warnings.simplefilter("ignore")
from concurrent.futures import ThreadPoolExecutor
from astropy.io import fits
ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
FP, FU, FQ = (os.path.join(ROOT, p) for p in ("tools/fpack.exe", "tools/funpack.exe", "target/release/fitszip.exe"))
def info(p):
    b = open(p, "rb").read(); o = []
    with fits.open(p, do_not_scale_image_data=True, ignore_missing_simple=True) as h:
        for i in range(len(h)):
            x = h[i]
            if isinstance(x, (fits.PrimaryHDU, fits.ImageHDU)) and x.header["NAXIS"]:
                d = [x.header[f"NAXIS{k+1}"] for k in range(x.header["NAXIS"])]; n = abs(x.header["BITPIX"]) // 8
                for k in d: n *= k
                a = x.fileinfo()["datLoc"]; o.append((x.header["BITPIX"], tuple(d), b[a:a+n]))
    return o
def run(*c): return subprocess.run(c, capture_output=True).returncode
# "-q 0" keeps floats lossless, but fpack refuses it for Rice and Hcompress (a mistake in this script until v1.0 dropped those two).
# They only make sense for integers; on floating-point data they are lossy and the check below discards them.
GZ = {"g1": ["-g1", "-q", "0"], "g2": ["-g2", "-q", "0"], "g2w": ["-g2", "-w", "-q", "0"]}
MODES = {"rice": ["-r"], "ricew": ["-r", "-w"], "hcomp": ["-h"], "hcompw": ["-h", "-w"], **GZ}
def fpack(p, raw, ref, T):
    """Size of every mode that gives back the same data, and the reason of each failure."""
    sizes, bad = {}, {}; z, u = os.path.join(T, "o"), os.path.join(T, "u.fits")
    for name, op in (GZ if ref and all(b < 0 for b, _, _ in ref) else MODES).items():
        for f in (z, u):
            if os.path.exists(f): os.remove(f)
        r = subprocess.run([FP, *op, "-C", "-O", z, p], capture_output=True, text=True, errors="replace")
        if r.returncode or not os.path.exists(z): bad[name] = "fpack: " + (r.stdout + r.stderr).strip()[:120]; continue
        n = os.path.getsize(z); r = subprocess.run([FU, "-C", "-O", u, z], capture_output=True, text=True, errors="replace")
        if r.returncode or not os.path.exists(u): bad[name] = "funpack: " + (r.stdout + r.stderr).strip()[:120]; continue
        try: ok = open(u, "rb").read() == raw if ref is None else info(u) == ref
        except Exception as e: ok = False
        if ok: sizes[name] = n
        else: bad[name] = "data differ"
    return sizes, bad
def one(p):
    raw = open(p, "rb").read(); r = {"file": os.path.basename(p), "bytes": len(raw), "fpack": {}}
    try: ref = info(p)
    except Exception as e: ref = None; r["note"] = f"astropy: {type(e).__name__}"
    r["kind"] = "; ".join(sorted({f"{b} {len(d)}D" for b, d, _ in ref})) if ref else "?"
    with tempfile.TemporaryDirectory() as T:
        z, u = os.path.join(T, "o"), os.path.join(T, "u.fits"); r["fpack"], r["fpack_failed"] = fpack(p, raw, ref, T)
        for name, op in (("fast", []), ("max", ["--max"])):
            for f in (z, u):
                if os.path.exists(f): os.remove(f)
            ok = run(FQ, "c", *op, p, z) == 0 and run(FQ, "d", z, u) == 0 and open(u, "rb").read() == raw
            r[name] = os.path.getsize(z) if ok else None; r["mode"] = open(z, "rb").read(5)[4]; r.setdefault("ver", 6)
    if r["fpack"]: r["best"] = min(r["fpack"], key=r["fpack"].get)
    return r
def show(r):
    pc = lambda x: f"{100*x/r['bytes']:5.1f}%" if x else " FAIL"
    b = r["fpack"].get(r.get("best")); d = lambda x: f"{100*(x/b-1):+6.1f}%" if b and x else "   n/a"
    print(f"{r['file'][:25]:25s} {r['kind'][:22]:22s} mode {r['mode']} {r['bytes']/1e6:5.1f}MB fpack {pc(b)} {r.get('best',''):6s} fast {pc(r['fast'])} {d(r['fast'])}  max {pc(r['max'])} {d(r['max'])}", flush=True)
if __name__ == "__main__":
    fs = sys.argv[2:] or sorted(glob.glob(os.path.join(ROOT, "data/public/*.fits")))
    with ThreadPoolExecutor(3) as ex:
        R = []
        for r in ex.map(one, fs): R.append(r); show(r); json.dump(R, open(sys.argv[1], "w"), indent=1)
    ok = [r for r in R if r["fpack"] and r["fast"] and r["max"]]; s = lambda k: sum(k(r) for r in ok) / 1e6
    print(len(R), "files,", len(ok), "comparable: raw", round(s(lambda r: r["bytes"])), "fpack", round(s(lambda r: r["fpack"][r["best"]]), 1), "fast", round(s(lambda r: r["fast"]), 1), "max", round(s(lambda r: r["max"]), 1), "MB; losses fast/max", sum(r["fast"] > r["fpack"][r["best"]] for r in ok), sum(r["max"] > r["fpack"][r["best"]] for r in ok))
