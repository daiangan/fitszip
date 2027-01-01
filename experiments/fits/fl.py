import numpy as np, gzip, lzma, os, time, imagecodecs
from astropy.io import fits
D=os.path.join(os.path.dirname(os.path.abspath(__file__)),'..','..','data','arp316','calib','')+'Master-Bias-Iso200_float.fit.gz'
with fits.open(D) as h: b=np.ascontiguousarray(h[0].data.astype(np.float32)); hdr=h[0].header
n=b.size; print('float32',b.shape,'min/max',b.min(),b.max(),'distintos',len(np.unique(b)))
rng=np.random.default_rng(0); s=b.ravel()[rng.integers(0,n,200000)].astype(np.float64)
best=None
for N in range(1,3000):
    z=s*65535*N; dev=np.abs(z-np.round(z)).max()
    if best is None or dev<best[1]: best=(N,dev)
    if dev<2e-2: print('retícula entera con N=',N,'desviación máx',dev); break
print('mejor N probado',best)
raw=b.tobytes()
def shuf(a):
    return np.ascontiguousarray(a.view(np.uint8).reshape(-1,4).T).tobytes()
t=time.time(); print('gzip -9 sin shuffle', round(len(gzip.compress(raw,9))*8/n,2),'bpp', round(time.time()-t,1),'s')
sh=shuf(b)
t=time.time(); print('zstd 19 + shuffle', round(len(imagecodecs.zstd_encode(sh,level=19))*8/n,2),'bpp', round(time.time()-t,1),'s')
t=time.time(); print('xz 9 + shuffle', round(len(lzma.compress(sh,preset=9))*8/n,2),'bpp', round(time.time()-t,1),'s')
print('archivo del repositorio (.fit.gz):', round(44476116*8/n,2),'bpp')
