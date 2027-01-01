"""Writes the synthetic FITS files behind tests/golden/*.fzip. usage: make.py OUTDIR
The compressed files were made once, by the release in their name, and must never be regenerated: they prove that every release reads them."""
import sys, os, numpy as np
out = sys.argv[1]; os.makedirs(out, exist_ok=True)
rng = np.random.Generator(np.random.PCG64(1))
def cards(l): return "".join(f"{c:<80}" for c in l + ["END"]).encode().ljust(-(-80 * (len(l) + 1) // 2880) * 2880)
def hdu(a, first=True, extra=(), kind="IMAGE"):
    bp = a.dtype.itemsize * 8 * (-1 if a.dtype.kind == "f" else 1)
    l = ["SIMPLE  =                    T" if first else f"XTENSION= '{kind:<8}'", f"BITPIX  = {bp:>20}", f"NAXIS   = {a.ndim:>20}"]
    l += [f"NAXIS{i+1}  = {n:>20}" for i, n in enumerate(a.shape[::-1])]
    if not first: l += ["PCOUNT  =                    0", "GCOUNT  =                    1"]
    d = a.astype(a.dtype.newbyteorder(">")).tobytes()
    return cards(l + list(extra)) + d.ljust(-(-len(d) // 2880) * 2880, b"\0")
def sky(h, w, base=800, noise=12): y, x = np.mgrid[:h, :w]; return base + 2 * np.hypot(y - h / 3, x - w / 2) + 3000 * np.exp(-((y - h / 2) ** 2 + (x - w / 3) ** 2) / 9) + rng.normal(0, noise, (h, w))
def u16(v): return (np.clip(np.rint(v), 0, 65535).astype(np.int64) - 32768).astype(np.int16)
def w(name, *parts): open(os.path.join(out, name + ".fits"), "wb").write(b"".join(parts))
m = sky(80, 96); m[::2, ::2] *= 0.6; m[1::2, 1::2] *= 0.7; m = np.rint(m) * 4; m[5, 7] += 1; m[60, 3] = 65535
w("cfa16", hdu(u16(m), extra=["BAYERPAT= 'RGGB    '"]))
w("mono16", hdu(u16(sky(70, 90))))
v = np.rint(sky(1600, 40, 300, 20)).astype(int); w("bands_holes16", hdu(u16(v // 4 * 5 + v % 4)))
f = sky(70, 90).astype(np.float32); w("float32", hdu(f))
rgb = np.stack([f / 65536 * k + rng.normal(0, 1e-4, f.shape) for k in (1, .8, .6)]).astype(np.float32); rgb[:, :, :20] = np.nan; rgb[:, 40:, 80:] = 0; rgb[1, 3, 50] = -0.0; rgb[2, 9, 60] = np.inf
w("rgb_blank32", hdu(rgb))
d = sky(64, 80) / 7; d[:, 70:] = np.nan; d[3, 3] = 1e300; w("float64", hdu(d))
w("float64_as32", hdu(sky(64, 80).astype(np.float32).astype(np.float64)))
w("scaled64", hdu(np.rint(sky(64, 80)) / 4)); w("palette64", hdu(np.sqrt(np.rint(sky(64, 80, 100, 4) / 8) + .3)))
i = np.rint(sky(64, 80, 90000, 300)).astype(np.int32); i[2, 2] = 2**31 - 1; w("int32", hdu(i)); w("int32_wide", hdu(np.rint(sky(64, 80, 9e6, 3e5)).astype(np.int32)))
w("int64", hdu(np.rint(sky(64, 80)).astype(np.int64) + 2**40))
c = sky(64, 72, 60, 2); w("cube8", hdu(np.stack([np.clip(c + k + rng.normal(0, .5, c.shape), 0, 255) for k in range(5)]).astype(np.uint8)))
w("interleaved8", hdu(np.stack([np.clip(c * k, 0, 255) for k in (1, .9, .7)], -1).astype(np.uint8)))
t = np.zeros((300, 12), np.uint8); t[:, 3] = np.arange(300) % 256; t[:, 7] = rng.integers(0, 5, 300)
w("extensions", hdu(np.zeros((0,), np.uint8)), hdu(u16(sky(60, 64)), False), hdu(t, False, kind="BINTABLE"), hdu(sky(50, 40).astype(np.float32), False), b"trailing bytes")
w("spectrum64", hdu(np.cumsum(rng.normal(0, 1, 5000)) + 1e3)); open(os.path.join(out, "not_fits.fits"), "wb").write(b"This is not a FITS file. " * 40)
