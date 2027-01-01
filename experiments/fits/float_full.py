"""fpack GZIP_2 (lossless, via astropy) on whole float32 files, bit-exact check. Usage: float_full.py file"""
import sys, io, os, json, time
import numpy as np
from astropy.io import fits
p = sys.argv[1]
with fits.open(p, memmap=False, do_not_scale_image_data=True) as h: a = h[0].data.astype(np.float32)
t = time.time(); b = io.BytesIO()
fits.HDUList([fits.PrimaryHDU(), fits.CompImageHDU(data=a, compression_type="GZIP_2", tile_shape=(1, 1, a.shape[-1]), quantize_level=0)]).writeto(b)
tc = time.time() - t; s = len(b.getvalue()); b.seek(0)
with fits.open(b) as h: ok = bool(np.array_equal(np.asarray(h[1].data, dtype=np.float32).view(np.uint32), a.view(np.uint32)))
print(json.dumps({"file": os.path.basename(p), "raw": os.path.getsize(p), "gzip2_bytes": s, "bpp": round(s*8/a.size, 3), "sec": round(tc, 1), "ok": ok}), flush=True)
