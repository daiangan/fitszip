import sys, os, warnings; warnings.simplefilter("ignore")
import numpy as np
from astropy.io import fits
for f in sys.argv[1:]:
    try:
        with fits.open(f, do_not_scale_image_data=True) as h:
            H = h[0].header; print(f"{os.path.basename(f)[:26]:26s} {os.path.getsize(f)/1e6:6.1f}MB", str(H.get("INSTRUME") or H.get("TELESCOP"))[:22], "|", "; ".join(f"{i}:{type(x).__name__[:7]} {x.header['BITPIX']} {'x'.join(str(x.header[f'NAXIS{k+1}']) for k in range(x.header['NAXIS']))}{' bayer' if 'BAYERPAT' in x.header else ''}" for i, x in enumerate(h) if x.header["NAXIS"])[:150])
    except Exception as e: print(os.path.basename(f), type(e).__name__, e)
