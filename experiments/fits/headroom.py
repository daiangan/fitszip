"""Where could further gains come from? Per plane, after lattice removal (one 512-row band in the middle):
 pred  = 0.5*log2(1+sum w^2): bits/pixel lost because the predictor averages noisy neighbours. This is all that a
         perfect prediction of the (locally smooth) mean could still save, assuming white noise.
 row/col = saving if each row / column offset of the residual were known for free (excess variance of row means).
 xrow  = correlation between row means of this plane's residual and those of the plane sharing its sensor rows.
 xpix  = strongest correlation of the residual with one of the other planes' residuals nearby.
 var   = saving from knowing local scale: residual log-spread after grouping by predicted level (robust)."""
import sys, os
os.environ.setdefault("OPENBLAS_NUM_THREADS", "2")
import numpy as np
from astropy.io import fits
R = 5
T = [(y, x) for y in range(-R, 1) for x in range(-R, R + 1) if (y < 0 or x < 0) and y*y + x*x <= 26]
rng = np.random.default_rng(1)
def resid(p):
    p = p.astype(np.float32); h, w = p.shape
    c = p[R:, R:w-R]; X = [p[R+dy:h+dy, R+dx:w-R+dx] for dy, dx in T]
    i = rng.integers(0, c.size, 60000)
    A = np.stack([x.ravel()[i] for x in X] + [np.ones(len(i), np.float32)], 1).astype(np.float64); b = c.ravel()[i].astype(np.float64)
    m = np.median(b); A[:, :-1] -= m; b = b - m; wt = np.ones(len(b))
    for _ in range(12):
        s = np.linalg.lstsq(A * wt[:, None], b * wt, rcond=None)[0]; r = np.abs(b - A @ s); wt = 1 / np.sqrt(np.maximum(r, 0.3 * np.median(r) + 1e-3))
    mu = sum(np.float32(k) * (x - np.float32(m)) for k, x in zip(s, X)) + np.float32(s[-1] + m)
    e = c - mu; sd = 1.4826 * np.median(np.abs(e - np.median(e))); return np.clip(e, -4*sd, 4*sd), s[:-1], sd
print(f"{'file':34s} plane  sd     pred   row    col    xrow   xpix(dy,dx,plane)")
for f in sys.argv[1:]:
    with fits.open(f) as hd: u = hd[0].data.astype(np.int64); bay = "BAYERPAT" in hd[0].header
    g = max(q for q in (1, 2, 4, 8, 16) if (u % q == 0).mean() > .99); u = u // g
    P = [u[i::2, j::2] for i in (0, 1) for j in (0, 1)] if bay else [u]
    y0 = P[0].shape[0] // 2 - 256; res = [resid(p[y0:y0+512]) for p in P]
    for k, (e, s, sd) in enumerate(res):
        v = e.var(); h, w = e.shape
        ex = lambda n, m: max(0, m.var() - v / n) / v
        lg = lambda q: -0.5 * np.log2(1 - min(q, .99))
        xr = np.corrcoef(e.mean(1), res[k ^ 1][0].mean(1))[0, 1] if bay else float("nan")
        best = (0,)
        for o in range(len(P)):
            if o >= k: break
            q = res[o][0]
            for dy in (-1, 0, 1):
                for dx in (-1, 0, 1):
                    a = e[2:-2, 2:-2]; b = q[2+dy:h-2+dy, 2+dx:w-2+dx]; r = ((a-a.mean())*(b-b.mean())).mean() / (a.std()*b.std())
                    if abs(r) > abs(best[0]): best = (round(float(r), 3), dy, dx, o)
        print(f"{os.path.basename(f)[:34]:34s} {k}  {sd:6.2f}  {0.5*np.log2(1+(s**2).sum()):.4f} {lg(ex(w, e.mean(1))):.4f} {lg(ex(h, e.mean(0))):.4f} {xr:6.2f}   {best}", flush=True)
