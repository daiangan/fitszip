"""Float32 exploration on a centre crop: predictors evaluated as residuals of the ordered-integer
view of the floats. Cost estimate (static, optimistic) = H(class|ctx) + H(top 2 mantissa bits|class,ctx) + raw bits + sign."""
import sys, os
import numpy as np
from astropy.io import fits
p = sys.argv[1]; S = int(sys.argv[2]) if len(sys.argv) > 2 else 900
with fits.open(p, memmap=True, do_not_scale_image_data=True) as h:
    d = h[0].data; y, x = (d.shape[1]-S)//2, (d.shape[2]-S)//2
    a = np.ascontiguousarray(d[:, y:y+S, x:x+S]).astype(np.float32)
print("##", os.path.basename(p)[:40])
for e in (16, 20, 23, 24, 25, 26, 28):
    z = a.astype(np.float64) * 2.0**e
    print(f" mult of 2^-{e}: {100*np.mean(z==np.rint(z)):.2f}%", end="")
print()
M = 4
def H(sym, ctx, ns):
    c = np.bincount(ctx * ns + sym, minlength=(ctx.max()+1)*ns).reshape(-1, ns).astype(float)
    t = c.sum(1, keepdims=True)
    with np.errstate(divide="ignore", invalid="ignore"): l = np.where(c > 0, c*np.log2(c/t), 0)
    return -l.sum() / len(sym)
def toint(f): 
    b = np.ascontiguousarray(f.astype(np.float32)).view(np.int32).astype(np.int64)
    return np.where(b < 0, -(b & 0x7FFFFFFF), b)
def cost(cur, pred):
    r = toint(cur) - toint(pred); ar = np.abs(r)
    k = np.where(ar > 0, np.floor(np.log2(np.maximum(ar, 1))).astype(int) + 1, 0)
    # context: local class energy (W, N, NW, NE) and predicted level
    kk = np.pad(k, 1, mode="edge"); e = kk[1:-1, :-2] + kk[:-2, 1:-1] + kk[:-2, :-2] + kk[:-2, 2:]
    q = np.digitize(e, np.unique(np.quantile(e, np.arange(1, 12)/12)))
    lv = np.digitize(pred, np.unique(np.quantile(pred, np.arange(1, 16)/16)))
    ctx = (q*16 + lv).ravel(); kf = k.ravel(); a_ = ar.ravel()
    h = H(kf, ctx, 34)
    top = np.where(kf >= 3, (a_ >> np.maximum(kf-3, 0)) & 3, 0)
    h += H(top, ctx*34 + kf, 4) + np.mean(np.maximum(kf-3, 0)) + np.mean(kf > 0)
    return h
def sh(c, dy, dx): return a[c, M+dy:S-M+dy, M+dx:S-M+dx].astype(np.float64)
same12 = [(0,-1),(0,-2),(0,-3),(-1,-2),(-1,-1),(-1,0),(-1,1),(-1,2),(-2,-1),(-2,0),(-2,1),(-3,0)]
same24 = [(dy,dx) for dy in range(-3,1) for dx in range(-3,4) if dy < 0 or dx < 0]
other9 = [(dy,dx) for dy in (-1,0,1) for dx in (-1,0,1)]
other25 = [(dy,dx) for dy in range(-2,3) for dx in range(-2,3)]
rng = np.random.default_rng(1); N = (S-2*M)**2; idx = rng.integers(0, N, 60000)
def fit(c, taps):
    X = np.stack([sh(cc, dy, dx).ravel() for cc, dy, dx in taps] + [np.ones(N)], 1); t = sh(c, 0, 0).ravel()
    A, b = X[idx], t[idx]; w = np.ones(len(b)); 
    for _ in range(7):
        s = np.sqrt(w)[:, None]; sol = np.linalg.lstsq(A*s, b*s[:, 0], rcond=None)[0]
        r = np.abs(b - A@sol); w = 1/np.maximum(r, 0.05*np.median(r) + 1e-12)
    return (X@sol).reshape(S-2*M, S-2*M)
def tot(name, f): 
    v = [f(c) for c in range(3)]; print(f" {name:34s} {np.mean(v):.3f}  {[round(float(q),2) for q in v]}", flush=True)
tot("W", lambda c: cost(sh(c,0,0), sh(c,0,-1)))
tot("same12", lambda c: cost(sh(c,0,0), fit(c, [(c,)+o for o in same12])))
tot("same24", lambda c: cost(sh(c,0,0), fit(c, [(c,)+o for o in same24])))
def order(o, ot):
    pos = {c: i for i, c in enumerate(o)}
    return lambda c: cost(sh(c,0,0), fit(c, [(c,)+q for q in same24] + [(b,)+q for b in o[:pos[c]] for q in ot]))
tot("same24+prev ch 3x3, order RGB", order((0,1,2), other9))
tot("same24+prev ch 3x3, order GRB", order((1,0,2), other9))
tot("same24+prev ch 5x5, order GRB", order((1,0,2), other25))
