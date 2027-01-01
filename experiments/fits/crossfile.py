"""How much does another frame of the same camera tell about this one? Correlation r between prediction residuals
(clipped at 4 sd) of two files, same pixels; ideal saving = -0.5*log2(1-r^2) bits/pixel. One 512-row band, plane 0.
Residuals of each pair come from independent noise, so only fixed sensor patterns (or identical sky) correlate."""
import sys, os, re, itertools, io, gzip
sys.argv, files = sys.argv[:1], sys.argv[1:]
import numpy as np
src = open(os.path.join(os.path.dirname(__file__), "headroom.py"), encoding="utf-8").read().split('print(f"{\'file\'')[0]; exec(src)
G = {}
for f in files:
    with fits.open(f) as hd: u = hd[0].data.astype(np.int64); h = hd[0].header
    bay = "BAYERPAT" in h; g = max(q for q in (1, 2, 4, 8, 16) if (u % q == 0).mean() > .99); u = u // g
    p = u[::2, ::2] if bay else u; y0 = p.shape[0] // 2 - 256
    e, _, sd = resid(p[y0:y0+512]); G.setdefault((h.get("INSTRUME"), u.shape), []).append((os.path.basename(os.path.dirname(f)) + "/" + os.path.basename(f)[:30], e, sd))
for k, v in G.items():
    print(k)
    for (a, ea, sa), (b, eb, sb) in itertools.combinations(v, 2):
        r = np.corrcoef(ea.ravel(), eb.ravel())[0, 1]; print(f"  r {r:6.3f}  saves {-0.5*np.log2(1-r*r):.4f} bpp   {a} | {b}")
