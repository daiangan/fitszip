import sys, numpy as np
from astropy.io import fits
from math import gcd
from functools import reduce
path = sys.argv[1]
d = fits.getdata(path, uint=True).astype(np.int64)
g = int(reduce(gcd, np.unique(d)[:5000].tolist()+[0])) or 1
g = int(np.gcd.reduce(d.ravel()[::7]))
img = (d//g).astype(np.int32)
print(path, img.shape, 'gcd', g, 'range', img.min(), img.max())
H,W = img.shape
M=3
def H0(res, ctx=None):
    r = res.ravel(); 
    if ctx is None:
        v,c = np.unique(r, return_counts=True); p=c/c.sum(); return -(p*np.log2(p)).sum()
    c_ = ctx.ravel(); tot=0.0; n=len(r)
    for k in np.unique(c_):
        m = c_==k; v,c = np.unique(r[m], return_counts=True); p=c/c.sum(); tot += -(c*np.log2(p)).sum()
    return tot/n
def sh(dy,dx):  # value at (y+dy,x+dx) for interior
    return img[M+dy:H-M+dy, M+dx:W-M+dx].astype(np.float32)
cur = img[M:H-M, M:W-M]
W_,N_,NW,NE = sh(0,-1),sh(-1,0),sh(-1,-1),sh(-1,1)
# MED
med = np.where(NW>=np.maximum(W_,N_), np.minimum(W_,N_), np.where(NW<=np.minimum(W_,N_), np.maximum(W_,N_), W_+N_-NW))
r_med = cur - np.rint(med).astype(np.int32)
print('MED H0 %.3f'%H0(r_med))
# neighbor sets
sets = {
 'avg4': [(0,-1),(-1,0),(-1,-1),(-1,1)],
 'ls6': [(0,-1),(-1,0),(-1,-1),(-1,1),(0,-2),(-2,0)],
 'ls12':[(0,-1),(0,-2),(0,-3),(-1,-2),(-1,-1),(-1,0),(-1,1),(-1,2),(-2,-1),(-2,0),(-2,1),(-3,0)],
 'ls24':[(dy,dx) for dy in range(-3,1) for dx in range(-3,4) if (dy<0 or dx<0)][:24],
}
rng = np.random.default_rng(1)
ys = rng.integers(M,H-M,400000); xs = rng.integers(M,W-M,400000)
res={}
for name,offs in sets.items():
    A = np.stack([img[ys+dy, xs+dx].astype(np.float64) for dy,dx in offs],1)
    b = img[ys,xs].astype(np.float64)
    A1 = np.hstack([A, np.ones((len(b),1))])
    w,*_ = np.linalg.lstsq(A1,b,rcond=None)
    pred = sum(w[i]*sh(dy,dx) for i,(dy,dx) in enumerate(offs)) + w[-1]
    r = cur - np.rint(pred).astype(np.int32)
    res[name]=(r,pred)
    print(name,'K=%d'%len(offs),'H0 %.3f'%H0(r), 'std %.3f'%r.std())
# contexts
r,pred = res['ls12']
act = (np.abs(W_-NW)+np.abs(N_-NW)+np.abs(NE-N_)+np.abs(sh(0,-2)-W_)).astype(np.float32)
q = np.digitize(act, [2,4,6,9,13,19,28,45,80,160])
lev = np.digitize(pred, np.quantile(pred, [1/8*i for i in range(1,8)]))
print('ls12 | act ctx  %.3f'%H0(r,q))
print('ls12 | act x level ctx  %.3f'%H0(r,q*8+lev))
# local-variance context from neighbor residuals of ls12 (causal)
rr = np.zeros_like(img, dtype=np.float32); rr[M:H-M,M:W-M]=np.abs(r)
e = (rr[M:H-M,M-1:W-M-1]+rr[M-1:H-M-1,M:W-M]+rr[M-1:H-M-1,M-1:W-M-1]+rr[M-1:H-M-1,M+1:W-M+1]+0.5*rr[M:H-M,M-2:W-M-2]+0.5*rr[M-2:H-M-2,M:W-M])
q2 = np.digitize(e, np.quantile(e,[i/16 for i in range(1,16)]))
print('ls12 | err-energy(16) %.3f'%H0(r,q2))
print('ls12 | err-energy(16) x level(8) %.3f'%H0(r,q2*8+lev))
