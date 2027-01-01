import numpy as np, io, json, os
from fits_bench import load_u16, planes, fits_tile_size
from astropy.io import fits
D=os.path.join(os.path.dirname(os.path.abspath(__file__)),'..','..','data','arp316','')
files=[D+f'CFA/Arp316_Session1_CFA_0000{i}.fit.gz' for i in (1,2,3,4)]
us=[load_u16(f)[0] for f in files]
# 1) Rice/Hcompress/GZIP2 sobre los 4 planos separados (comparacion justa para fpack)
u=us[0]; n=u.size
P=[np.ascontiguousarray(p) for p in planes(u)]
for label,ct,tile in [('Rice',"RICE_1",(1,P[0].shape[1])),('GZIP2',"GZIP_2",(1,P[0].shape[1])),('Hcompress',"HCOMPRESS_1",(16,P[0].shape[1]))]:
    s=sum(fits_tile_size(p,ct,tile) for p in P)
    print(f'fpack {label} en 4 planos: {s*8/n:.3f} bpp')
# 2) correlacion del ruido de alta frecuencia entre fotogramas
def hp(plane):
    x=plane.astype(np.float64)
    nb=(x[:-2,1:-1]+x[2:,1:-1]+x[1:-1,:-2]+x[1:-1,2:])/4
    return x[1:-1,1:-1]-nb
def sig(r): return 1.4826*np.median(np.abs(r-np.median(r)))
H=[[hp(p) for p in planes(x)] for x in us]
# bias maestro (flotante) -> mismo tratamiento
with fits.open(D+'calib/Master-Bias-Iso200_float.fit.gz') as h: b=h[0].data.astype(np.float64)
Hb=[hp(p) for p in planes(b)]
def corr(ra,rb):
    s_a,s_b=sig(ra),sig(rb); m=(np.abs(ra)<4*s_a)&(np.abs(rb)<4*s_b)
    return float(np.corrcoef(ra[m],rb[m])[0,1])
for j in (1,2,3):
    cs=[corr(H[0][k],H[j][k]) for k in range(4)]
    print(f'corr ruido alta frecuencia fotograma1 vs {j+1}: '+', '.join(f'{c:.3f}' for c in cs)+f'  -> ahorro estimado {np.mean([-0.5*np.log2(1-c*c) for c in cs]):.3f} bpp')
cb=[corr(H[0][k],Hb[k]) for k in range(4)]
print('corr fotograma1 vs master bias: '+', '.join(f'{c:.3f}' for c in cb))
# 3) estructura del histograma: valores distintos usados vs rango
v=np.unique(u); print('valores distintos',len(v),'rango',int(u.min()),int(u.max()))
print('bits bajos: fraccion de pixeles con LSB=0 ->',float((u&1==0).mean()))
