"""Find the dominant value lattice (v = c + g*k) and describe the pixels that break it."""
import sys, os
import numpy as np
from astropy.io import fits
for p in sys.argv[1:]:
    with fits.open(p) as h: u = h[0].data.astype(np.int64)
    print(os.path.basename(p), u.shape)
    for g in (2, 4, 8, 16, 32):
        c = np.bincount((u % g).ravel(), minlength=g); r = int(c.argmax())
        print(f"  g={g}: residue {r} covers {100*c[r]/u.size:.5f}%  exceptions {u.size-c[r]}")
    g = max(gg for gg in (1, 2, 4, 8, 16) if np.bincount((u % gg).ravel()).max() > 0.99 * u.size)
    r = int(np.bincount((u % g).ravel()).argmax())
    ys, xs = np.nonzero(u % g != r)
    if len(ys):
        v, n = np.unique(u[ys, xs], return_counts=True); o = np.argsort(-n)[:8]
        print(f"  best g={g}: exception values {v.min()}..{v.max()}, distinct {len(v)}, top {[(int(v[i]), int(n[i])) for i in o]}")
        print("  first positions", list(zip(ys[:6].tolist(), xs[:6].tolist())), "rows used", len(np.unique(ys)), "cols used", len(np.unique(xs)))
        for y, x in list(zip(ys, xs))[:3]:
            if 2 <= y < u.shape[0]-2 and 2 <= x < u.shape[1]-2: print("   ", int(u[y,x]), "same-colour W/E/N/S", [int(u[y,x-2]), int(u[y,x+2]), int(u[y-2,x]), int(u[y+2,x])])
