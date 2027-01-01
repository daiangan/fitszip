"""Is the histogram of raw codes uneven (missing or favoured codes)? Per Bayer plane, after lattice removal.
Prints the information (bits/pixel) that knowing the smooth-vs-actual histogram ratio could save at most."""
import sys, gzip, io, os
import numpy as np
from astropy.io import fits
for p in sys.argv[1:]:
    b = open(p, "rb").read(); b = gzip.decompress(b) if b[:2] == b"\x1f\x8b" else b
    with fits.open(io.BytesIO(b)) as h: u = h[0].data.astype(np.int64); bay = "BAYERPAT" in h[0].header
    g = max(q for q in (1, 2, 4, 8, 16) if (u % q == 0).mean() > .99); u = u // g
    P = [u[i::2, j::2] for i in (0, 1) for j in (0, 1)] if bay else [u]
    out = []
    for q in P:
        c = np.bincount(q.ravel()).astype(float); k = np.exp(-0.5 * (np.arange(-12, 13) / 4.0) ** 2); k /= k.sum()
        s = np.convolve(c, k, "same"); m = (c > 0) & (s > 0); gain = (c[m] * np.log2(c[m] / s[m])).sum() / c.sum()
        t = int(c.argmax()); out.append(f"{gain:.4f}")
    print(os.path.basename(p)[:34], "g", g, "gain/plane", out, "| codes around last plane's mode:", c[t-8:t+9].astype(int).tolist())
