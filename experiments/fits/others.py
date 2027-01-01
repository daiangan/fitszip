"""Other lossless compressors on the same files, every round trip checked in memory. usage: others.py out.json
Image data units are byte-shuffled (or given as images to the image codecs); everything else in the file counts as xz."""
import sys, os, json, lzma, bz2, warnings; warnings.simplefilter("ignore")
from concurrent.futures import ProcessPoolExecutor
import numpy as np, imagecodecs as ic
from astropy.io import fits
ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
def units(p):
    b = open(p, "rb").read(); o = []; last = 0; rest = b""
    with fits.open(p, do_not_scale_image_data=True, ignore_missing_simple=True) as h:
        for i in range(len(h)):
            x = h[i]
            if isinstance(x, (fits.PrimaryHDU, fits.ImageHDU)) and x.header["NAXIS"]:
                d = [x.header[f"NAXIS{k+1}"] for k in range(x.header["NAXIS"])][::-1]; bp = x.header["BITPIX"]; t = f">{'f' if bp < 0 else 'i' if bp > 8 else 'u'}{abs(bp)//8}"
                n = int(np.prod(d, dtype=np.int64)) * (abs(bp) // 8); a = x.fileinfo()["datLoc"]
                if n: rest += b[last:a]; last = a + n; o.append(np.frombuffer(b[a:a+n], t).reshape(d))
    return b, o, rest + b[last:]
def sh(a): return np.frombuffer(a.tobytes(), np.uint8).reshape(-1, a.itemsize).T.tobytes()
def unsh(s, a): return np.frombuffer(s, np.uint8).reshape(a.itemsize, -1).T.tobytes()
def stream(enc, dec, shuffled=True):
    def f(a):
        s = sh(a) if shuffled else a.tobytes(); c = enc(s); d = bytes(dec(c)); assert (unsh(d, a) if shuffled else d) == a.tobytes(); return len(c)
    return f
def planes(a):
    """Integer image as unsigned planes, or None when the codec has no matching type."""
    a = a.reshape((-1,) + a.shape[-2:]) if a.ndim > 1 else a.reshape(1, 1, -1)
    if a.dtype.kind == "f" or a.itemsize > 2: return None
    return a.astype(np.uint8) if a.itemsize == 1 else (a.astype(np.int32) + 32768).astype(np.uint16)
def image(enc, dec):
    def f(a):
        p = planes(a)
        if p is None: return None
        n = 0
        for q in p: q = np.ascontiguousarray(q); c = enc(q); assert np.array_equal(np.asarray(dec(c)).reshape(q.shape), q); n += len(c)
        return n
    return f
def pco(a):
    if a.itemsize == 1: return None
    v = np.ascontiguousarray(a.ravel().astype(a.dtype.newbyteorder("="))); u = v.view(f"u{a.itemsize}"); c = ic.pcodec_encode(v, level=8)
    d = np.asarray(ic.pcodec_decode(c, shape=v.shape, dtype=v.dtype)); assert np.array_equal(d.view(u.dtype), u); return len(c)
C = {"zstd 19": stream(lambda s: ic.zstd_encode(s, level=19), ic.zstd_decode), "xz 6": stream(lzma.compress, lzma.decompress), "bzip2 9": stream(bz2.compress, bz2.decompress, False),
     "pcodec 8": pco, "JPEG-LS": image(ic.jpegls_encode, ic.jpegls_decode), "JPEG XL e7": image(lambda q: ic.jpegxl_encode(q, lossless=True, effort=7), ic.jpegxl_decode)}
def one(f):
    b, u, rest = units(os.path.join(ROOT, "data", f)); r = {"bytes": len(b), "kinds": sorted({a.dtype.str for a in u})}; x = len(lzma.compress(rest))
    for n, c in C.items():
        try: s = [c(a) for a in u]; r[n] = sum(s) + x if u and None not in s else None
        except Exception as e: r[n] = None; r.setdefault("errors", {})[n] = f"{type(e).__name__}: {e}"[:150]
    return f, r
if __name__ == "__main__":
    fs = [f"{s}/{r['file']}" for s in ("public", "holdout", "holdout2") for r in json.load(open(os.path.join(ROOT, f"experiments/fits/results/{s}_v07.json"))) if r["fpack"] and r["fast"]]
    R = {}
    with ProcessPoolExecutor(2) as ex:
        for f, r in ex.map(one, fs): R[f] = r; json.dump(R, open(sys.argv[1], "w"), indent=1); print(f, r, flush=True)
