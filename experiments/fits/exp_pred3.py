import sys, numpy as np
from astropy.io import fits
path=sys.argv[1]
d=fits.getdata(path,uint=True).astype(np.int32)
H,W=d.shape; M=8
def Hc(r,c):
    r=r.ravel(); c=c.ravel()
    key=c.astype(np.int64)*100000+(r+50000)
    u,cnt=np.unique(key,return_counts=True); cc=u//100000
    uc,inv=np.unique(cc,return_inverse=True); tot=np.bincount(inv,weights=cnt)
    return -(cnt*np.log2(cnt/tot[inv])).sum()/len(r)
same=[(0,-2),(0,-4),(-2,-4),(-2,-2),(-2,0),(-2,2),(-2,4),(-4,-2),(-4,0),(-4,2),(0,-6),(-6,0)]
other=[(0,-1),(0,-3),(-1,-1),(-1,0),(-1,1),(-1,-2),(-1,2),(-1,-3),(-1,3),(-2,-1),(-2,1),(-3,0),(-3,-1),(-3,1)]
def run(offs,tag):
    tot=0; n=0
    for i in (0,1):
        for j in (0,1):
            ys0=np.arange(M+((i-M)%2),H-M,2); xs0=np.arange(M+((j-M)%2),W-M,2)
            Y,X=np.meshgrid(ys0,xs0,indexing='ij')
            rng=np.random.default_rng(2); idx=rng.integers(0,Y.size,250000)
            yy=Y.ravel()[idx]; xx=X.ravel()[idx]
            A=np.hstack([np.stack([d[yy+dy,xx+dx].astype(np.float64) for dy,dx in offs],1),np.ones((len(yy),1))])
            b=d[yy,xx].astype(np.float64); wts=np.ones(len(b))
            for it in range(6):
                sw=np.sqrt(wts); w,*_=np.linalg.lstsq(A*sw[:,None],b*sw,rcond=None)
                r=b-A@w; wts=1.0/np.maximum(np.abs(r),1.0)
            pred=sum(w[k]*d[Y+dy,X+dx].astype(np.float32) for k,(dy,dx) in enumerate(offs))+w[-1]
            cur=d[Y,X]; res=cur-np.rint(pred).astype(np.int32)
            lev=np.digitize(pred,np.quantile(pred[::31,::31],[q/32 for q in range(1,32)]))
            h=Hc(res,lev); tot+=h*res.size; n+=res.size
            print(tag,'class',i,j,'%.3f'%h,flush=True)
    print(tag,'MEAN %.3f'%(tot/n),flush=True)
run(same,'same-color only')
run(same+other,'same+other-color')
