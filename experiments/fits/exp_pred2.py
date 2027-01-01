import sys, numpy as np
from astropy.io import fits
path=sys.argv[1]; split = len(sys.argv)>2 and sys.argv[2]=='bayer'
d = fits.getdata(path, uint=True).astype(np.int64)
g = int(np.gcd.reduce(d.ravel()[::7])) or 1
img_all=(d//g).astype(np.int32)
planes = [img_all[i::2, j::2] for i in (0,1) for j in (0,1)] if split else [img_all]
M=3
def Hc(r,c):
    r=r.ravel(); c=c.ravel(); tot=0.0
    key = c.astype(np.int64)*100000 + (r+50000)
    u,cnt = np.unique(key, return_counts=True)
    cc = u//100000
    # per ctx totals
    uc,inv = np.unique(cc, return_inverse=True); tot_c = np.bincount(inv, weights=cnt)
    p = cnt/tot_c[inv]
    return -(cnt*np.log2(p)).sum()/len(r)
def run(img, tag):
    H,W=img.shape
    def sh(dy,dx): return img[M+dy:H-M+dy, M+dx:W-M+dx].astype(np.float32)
    cur=img[M:H-M,M:W-M]
    offs=[(0,-1),(0,-2),(0,-3),(-1,-2),(-1,-1),(-1,0),(-1,1),(-1,2),(-2,-1),(-2,0),(-2,1),(-3,0)]
    rng=np.random.default_rng(1)
    ys=rng.integers(M,H-M,300000); xs=rng.integers(M,W-M,300000)
    A=np.hstack([np.stack([img[ys+dy,xs+dx].astype(np.float64) for dy,dx in offs],1),np.ones((300000,1))])
    b=img[ys,xs].astype(np.float64)
    wts=np.ones(len(b))
    for it in range(8):   # IRLS toward L1
        sw=np.sqrt(wts)
        w,*_=np.linalg.lstsq(A*sw[:,None],b*sw,rcond=None)
        r=b-A@w; wts=1.0/np.maximum(np.abs(r),1.0)
    pred=sum(w[i]*sh(dy,dx) for i,(dy,dx) in enumerate(offs))+w[-1]
    res=cur-np.rint(pred).astype(np.int32)
    out={}
    out['L1-LS12 H0']=Hc(res,np.zeros_like(res))
    for nl in (8,16,32):
        lev=np.digitize(pred,np.quantile(pred[::37,::37],[i/nl for i in range(1,nl)]))
        out['level%d'%nl]=Hc(res,lev)
    nl=16; lev=np.digitize(pred,np.quantile(pred[::37,::37],[i/nl for i in range(1,nl)]))
    rr=np.zeros(img.shape,np.float32); rr[M:H-M,M:W-M]=np.abs(res)
    e=(rr[M:H-M,M-1:W-M-1]+rr[M-1:H-M-1,M:W-M]+rr[M-1:H-M-1,M-1:W-M-1]+rr[M-1:H-M-1,M+1:W-M+1])
    for ne in (4,8):
        q2=np.digitize(e,np.quantile(e[::37,::37],[i/ne for i in range(1,ne)]))
        out['level16xE%d'%ne]=Hc(res,lev*ne+q2)
    # also sign/neighbor-bias context: sign of (W - pred), (N-pred)
    sb=(np.sign(sh(0,-1)-pred)+1)*3+(np.sign(sh(-1,0)-pred)+1)
    out['level16xE8xbias']=Hc(res,(lev*8+np.digitize(e,np.quantile(e[::37,::37],[i/8 for i in range(1,8)])))*9+sb.astype(int))
    print(tag,{k:round(v,3) for k,v in out.items()}, flush=True)
    return out
tot=0
for i,p in enumerate(planes):
    o=run(np.ascontiguousarray(p),'plane%d'%i)
print('gcd',g)
