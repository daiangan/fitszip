"""Inventory of FITS files: structure, camera, value statistics (gcd, distinct values). Read-only."""
import sys, os
import numpy as np
from astropy.io import fits

root = sys.argv[1]
KEYS = ("INSTRUME", "BAYERPAT", "BZERO", "BSCALE", "GAIN", "EXPTIME", "IMAGETYP", "STACKCNT", "PROGRAM", "SWCREATE")
for dp, _, fs in os.walk(root):
    for f in sorted(fs):
        p = os.path.join(dp, f)
        rel = os.path.relpath(p, root)
        size = os.path.getsize(p)
        if not f.lower().endswith((".fit", ".fits", ".fts", ".fz", ".gz")):
            print(f"{rel} | {size} B | not FITS by extension"); continue
        try:
            with fits.open(p, do_not_scale_image_data=True, memmap=False) as h:
                hd = h[0].header
                meta = {k: hd[k] for k in KEYS if k in hd}
                dims = [hd[f"NAXIS{i+1}"] for i in range(hd["NAXIS"])]
                a = h[0].data
                st = ""
                if a is not None:
                    v = a.ravel()
                    if v.dtype.kind in "iu":
                        g = int(np.gcd.reduce(v.astype(np.int64) - int(v[0])))
                        st = f"min {v.min()} max {v.max()} gcd {g}"
                    else:
                        s = v[:: max(1, v.size // 2_000_000)].astype(np.float64)
                        st = f"min {np.nanmin(v):.6g} max {np.nanmax(v):.6g} nan {int(np.isnan(v).sum())} distinct {len(np.unique(s))}/{s.size}"
                print(f"{rel} | {size} B | HDUs {len(h)} | BITPIX {hd['BITPIX']} {dims} | {meta} | {st}", flush=True)
        except Exception as e:
            print(f"{rel} | {size} B | ERROR {type(e).__name__}: {e}", flush=True)
