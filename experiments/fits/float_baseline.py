"""Lossless baselines for float32 FITS (bpp of 32). Usage: float_baseline.py file [crop]"""
import sys, io, os, json
import numpy as np, imagecodecs
from astropy.io import fits
p = sys.argv[1]; crop = int(sys.argv[2]) if len(sys.argv) > 2 else 0
with fits.open(p, memmap=True, do_not_scale_image_data=True) as h:
    d = h[0].data
    if crop:
        y, x = (d.shape[-2] - crop) // 2, (d.shape[-1] - crop) // 2
        d = d[..., y:y + crop, x:x + crop]
    a = np.ascontiguousarray(d).astype(np.float32)
n = a.size; r = {"file": os.path.basename(p), "crop": crop}; ok = {}
bits = a.view(np.uint32)
def fz(ct):
    b = io.BytesIO()
    tile = (1,) * (a.ndim - 1) + (a.shape[-1],)
    fits.HDUList([fits.PrimaryHDU(), fits.CompImageHDU(data=a, compression_type=ct, tile_shape=tile, quantize_level=0)]).writeto(b)
    s = len(b.getvalue()); b.seek(0)
    with fits.open(b) as h: ok[ct] = bool(np.array_equal(np.asarray(h[1].data, dtype=np.float32).view(np.uint32), bits))
    return s
r["fpack gzip2 q0"] = fz("GZIP_2"); r["fpack gzip1 q0"] = fz("GZIP_1")
sh = np.ascontiguousarray(bits.reshape(-1).view(np.uint8).reshape(-1, 4).T).tobytes()
z = imagecodecs.zstd_encode(sh, level=9); ok["zstd"] = imagecodecs.zstd_decode(z) == sh; r["zstd9+shuffle"] = len(z)
# Horizontal difference of the monotone integer view of the floats, then shuffle: a minimal predictor.
m = bits.astype(np.int64); m = np.where(m >> 31, -(m & 0x7FFFFFFF), m)
df = np.diff(m, axis=-1, prepend=0); zz = ((df << 1) ^ (df >> 63)).astype(np.uint64)
if zz.max() < 2**32:
    s2 = np.ascontiguousarray(zz.astype(np.uint32).reshape(-1).view(np.uint8).reshape(-1, 4).T).tobytes()
    r["intdiff+shuffle+zstd9 (size only)"] = len(imagecodecs.zstd_encode(s2, level=9))
out = {k: (round(v * 8 / n, 3) if isinstance(v, int) and k != "crop" else v) for k, v in r.items()}
out["low mantissa bit zero %"] = [round(100 * float(np.mean((bits & ((1 << b) - 1)) == 0)), 2) for b in (1, 4, 8)]
out["zeros %"] = round(100 * float(np.mean(a == 0)), 3); out["ok"] = ok
print(json.dumps(out), flush=True)
