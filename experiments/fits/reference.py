"""Saving when the residual of one frame is predicted from the mean residual of n OTHER frames of the same camera (a reference pattern).
usage: reference.py target ref1 ref2 ...   One 512-row band. Correlation measured, saving ideal: -0.5*log2(1-r^2)."""
import sys, os
sys.argv, files = sys.argv[:1], sys.argv[1:]
import numpy as np
exec(open(os.path.join(os.path.dirname(__file__), "headroom.py"), encoding="utf-8").read().split('print(f"{\'file\'')[0])
def band(f):
    with fits.open(f, memmap=False) as hd: u = hd[0].data; u = u[::2, ::2] if 'BAYERPAT' in hd[0].header else u; y = u.shape[0] // 2 - 256; u = u[y:y+512].astype(np.int64)
    g = max(q for q in (1, 2, 4, 8, 16) if (u % q == 0).mean() > .99); return resid(u // g)
e, _, sd = band(files[0]); m = np.zeros(e.shape); print(os.path.basename(files[0]), "sd", round(float(sd), 2))
for n, f in enumerate(files[1:], 1):
    q, _, s = band(f); m += q / s
    r = np.corrcoef(e.ravel(), m.ravel())[0, 1]
    if n in (1, 2, 4, 8, 12, 16, len(files) - 1): print(f"  n={n:2d} r {r:.3f} saves {-0.5*np.log2(1-r*r):.4f} bpp", flush=True)
