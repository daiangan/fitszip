"""Benchmark 16-bit FITS files: fitsq (real binary, sha256 round trip) vs fpack codecs via astropy,
JPEG-LS and JPEG XL. All sizes in bits per pixel. Usage: bench_all.py out.json file..."""
import sys, os, io, json, hashlib, subprocess, tempfile, time, gzip
import numpy as np
import imagecodecs
from astropy.io import fits

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..")
FITSQ = os.path.join(ROOT, "target", "release", "fitszip.exe" if os.name == "nt" else "fitsq")

def read(p):
    raw = open(p, "rb").read()
    return gzip.decompress(raw) if raw[:2] == b"\x1f\x8b" else raw

def astropy_fpack(u, ctype, tile):
    b = io.BytesIO()
    fits.HDUList([fits.PrimaryHDU(), fits.CompImageHDU(data=u, compression_type=ctype, tile_shape=tile)]).writeto(b)
    n = len(b.getvalue()); b.seek(0)
    with fits.open(b) as h:
        ok = np.array_equal(h[1].data, u)
    return n, ok

def main():
    out, rows = sys.argv[1], []
    tmp = tempfile.mkdtemp()
    for p in sys.argv[2:]:
        buf = read(p)
        with fits.open(io.BytesIO(buf)) as h:
            hd = h[0].header; u = np.ascontiguousarray(h[0].data).astype(np.uint16)
        n, W = u.size, u.shape[1]
        r = {"file": os.path.relpath(p, os.path.join(ROOT, "data")), "camera": hd.get("INSTRUME"), "type": hd.get("IMAGETYP"), "ok": {}}
        bpp = lambda s: round(s * 8 / n, 3)
        fq, bk = os.path.join(tmp, "a.fq"), os.path.join(tmp, "b.fits")
        t = time.time(); subprocess.run([FITSQ, "c", p, fq], check=True, capture_output=True); r["t_c+verify"] = round(time.time() - t, 2)
        t = time.time(); subprocess.run([FITSQ, "d", fq, bk], check=True); r["t_d"] = round(time.time() - t, 2)
        r["ok"]["fitsq"] = hashlib.sha256(open(bk, "rb").read()).digest() == hashlib.sha256(buf).digest()
        r["fitsq"] = bpp(os.path.getsize(fq))
        for lab, ct, tile in () if os.environ.get("NO_FPACK") else (("rice", "RICE_1", (1, W)), ("hcomp", "HCOMPRESS_1", (16, W)), ("gzip2", "GZIP_2", (1, W))):
            try:
                s, ok = astropy_fpack(u, ct, tile); r[lab] = bpp(s); r["ok"][lab] = bool(ok)
            except Exception as e:
                r[lab] = None; r["ok"][lab] = f"{type(e).__name__}: {e}"[:80]
        # Same tolerant lattice as fitsq v0.2 so that JPEG-LS / JPEG XL get equal preprocessing.
        # Their sizes exclude the (few hundred) exceptions, which slightly favours them.
        g = max(q for q in (1, 2, 4, 8, 16, 32) if np.bincount((u % q).ravel()).max() >= 0.99 * n)
        c0 = int(np.bincount((u % g).ravel()).argmax()); k = (np.maximum(u, c0) - c0) // g
        k = k.astype(np.uint16); r["n_exceptions"] = int(np.count_nonzero(u != k.astype(np.int64) * g + c0))
        bayer = "BAYERPAT" in hd and W % 2 == 0 and u.shape[0] % 2 == 0
        P = [np.ascontiguousarray(k[i::2, j::2]) for i in (0, 1) for j in (0, 1)] if bayer else [k]
        r["gcd"] = g
        e = [imagecodecs.jpegls_encode(a) for a in P]
        r["ok"]["jls"] = all(np.array_equal(imagecodecs.jpegls_decode(x), a) for x, a in zip(e, P)); r["jls_prep"] = bpp(sum(map(len, e)))
        e = [imagecodecs.jpegxl_encode(a, lossless=True, effort=7) for a in P]
        r["ok"]["jxl"] = all(np.array_equal(imagecodecs.jpegxl_decode(x), a) for x, a in zip(e, P)); r["jxl7_prep"] = bpp(sum(map(len, e)))
        best = min((x for x in (r.get("rice"), r.get("hcomp"), r.get("gzip2")) if x), default=float("nan"))
        r["vs_best_fpack_%"] = round(100 * (r["fitsq"] / best - 1), 1)
        r["low2bits_%"] = [round(100 * float(np.mean((u & 3) == q)), 2) for q in range(4)]
        rows.append(r); json.dump(rows, open(out, "w"), indent=1)
        print(json.dumps(r), flush=True)

main()
