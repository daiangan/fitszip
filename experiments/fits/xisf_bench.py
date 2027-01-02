"""XISF (PixInsight) against fitszip: the pixels of public .xisf files, and simulated intermediate files, with the codecs of XISF
(lz4hc, zlib, zstd, all after byte shuffling) and with fitszip on a FITS file with the same samples. Every round trip is checked.
Needs lz4 and zstandard. usage, from the root of the repository: xisf_bench.py real|time|sim|sim2
Files of data/xisf, all from GitHub: nina and color1024 (bcolyn/xisf4j, src/test/resources/samples: nina.xisf, color_1024.xisf),
rustafits (eg013ra1n/rustafits, tests/test.xisf), master_drizzle and master_corrected (macmade/DotNetXISF, Test Files)."""
import sys,os,struct,re,zlib,time,subprocess,glob,tempfile
import numpy as np, lz4.block, zstandard
from astropy.io import fits
from concurrent.futures import ThreadPoolExecutor
EXE=os.path.abspath('target/release/fitszip.exe'); DT={'UInt8':'u1','UInt16':'<u2','UInt32':'<u4','Float32':'<f4','Float64':'<f8'}
def unsh(b,n,s): a=np.frombuffer(b,'u1'); m=n//s; return a[:m*s].reshape(s,m).T.tobytes()+b[m*s:]
def sh(a): return a.view('u1').reshape(-1,a.itemsize).T.tobytes()
def images(p):
    b=open(p,'rb').read(); k=struct.unpack('<I',b[8:12])[0]; x=b[16:16+k].decode('utf-8','replace'); o=[]
    for t in re.findall(r'<Image\b[^>]*>',x):
        g=lambda n: (re.search(n+r'="([^"]*)"',t) or [0,''])[1]
        _,a,n=g('location').split(':'); d=b[int(a):int(a)+int(n)]; dt=np.dtype(DT[g('sampleFormat')]); c=g('compression')
        if c:
            q=c.split(':'); N=int(q[1]); d=lz4.block.decompress(d,uncompressed_size=N) if 'lz4' in q[0] else zlib.decompress(d) if 'zlib' in q[0] else zstandard.decompress(d,N)
            if '+sh' in q[0]: d=unsh(d,N,int(q[2]))
        w,h,ch=map(int,g('geometry').split(':')); o.append((g('id') or 'img',np.frombuffer(d,dt).reshape(ch,h,w),c))
    return o
def tofits(a,p):
    if a.dtype==np.dtype('<u2'): v=(a.astype('i4')-32768).astype('>i2'); bp=16
    else: v=a.astype('>f4'); bp=-32; assert v.astype('<f4').tobytes()==a.tobytes()
    if v.shape[0]==1: v=v[0]
    c=['SIMPLE  =                    T',f'BITPIX  = {bp:20d}',f'NAXIS   = {v.ndim:20d}']+[f'NAXIS{i+1}  = {n:20d}' for i,n in enumerate(v.shape[::-1])]+(['BZERO   =                32768'] if bp==16 else [])+['END']
    d=v.tobytes(); open(p,'wb').write(''.join(s.ljust(80) for s in c).ljust(2880).encode()+d+b'\0'*(-len(d)%2880))
def bench(name,a,timed=False):
    a=np.ascontiguousarray(a); r=a.tobytes(); s=sh(a); n=len(r); o={}; T={}
    for k,c,d in (('lz4hc+sh',lambda:lz4.block.compress(s,mode='high_compression',compression=9,store_size=False),lambda z:lz4.block.decompress(z,uncompressed_size=n)),('zlib+sh',lambda:zlib.compress(s,6),zlib.decompress),('zstd+sh',lambda:zstandard.compress(s,3),zstandard.decompress),('zstd19+sh',lambda:zstandard.compress(s,19) if n<3e7 else None,zstandard.decompress)):
        t=time.time(); z=c(); t1=time.time()-t
        if z is None: o[k]=None; continue
        t=time.time(); assert d(z)==s; T[k]=(t1,time.time()-t); o[k]=len(z)
    with tempfile.TemporaryDirectory(dir='target') as D:
        f,z,u=(os.path.join(D,q) for q in ('a.fits','a.fzip','b.fits')); tofits(a,f)
        for k,op in (('fitszip',[]),('fitszip max',['--max'])):
            if os.path.exists(u): os.remove(u)
            t=time.time(); subprocess.run([EXE,'c',*op,f,z],check=True,capture_output=True); t1=time.time()-t; t=time.time(); subprocess.run([EXE,'d',z,u],check=True,capture_output=True); T[k]=(t1,time.time()-t)
            assert open(u,'rb').read()==open(f,'rb').read(); o[k]=os.path.getsize(z); os.remove(z)
    b=min(v for k,v in o.items() if v and 'fitszip' not in k); print(f"{name[:34]:34s} {str(a.dtype):6s} {n/1e6:6.1f} MB | "+' '.join(f"{k} {100*(1-v/n):.1f}%" if v else f'{k} -' for k,v in o.items())+f" | fitszip vs best codec {100*(o['fitszip']/b-1):+.1f}%  vs zlib+sh {100*(o['fitszip']/o['zlib+sh']-1):+.1f}%",flush=True)
    if timed: print('   s comp/decomp',{k:tuple(round(x,1) for x in v) for k,v in T.items()},flush=True)
if __name__=='__main__':
    if sys.argv[1]=='real':
        J=[(os.path.basename(p)[:-5]+':'+i,a) for p in sorted(glob.glob('data/xisf/*.xisf')) for i,a,c in images(p) if i!='crop_mask']
        with ThreadPoolExecutor(3) as ex: list(ex.map(lambda j:bench(*j),J))
    if sys.argv[1]=='time': bench('rustafits timed',images('data/xisf/rustafits.xisf')[0][1],True)
    if sys.argv[1]=='sim':
        g=lambda p: fits.getdata(p).astype('f8')/65535
        L,Dk,F=g('data/mono/light1.fits'),g('data/mono/dark_L.fits'),g('data/mono/flat_L.fits'); cal=np.clip((L-Dk)/((F-Dk)/np.mean(F-Dk))+0.002,0,1).astype('<f4')[800:2848,1000:4072]
        def lan(a,d,ax):
            k=np.arange(-2,4); w=np.sinc(k-d)*np.sinc((k-d)/3); w/=w.sum(); return sum(c*np.roll(a,-i,ax) for i,c in zip(k,w))
        reg=np.clip(lan(lan(cal.astype('f8'),.37,0),.61,1),0,1).astype('<f4')
        B=fits.open(glob.glob('data/arp316/CFA/Arp316_Session2_CFA_00001.fit*')[0],do_not_scale_image_data=True)[0]; b=(B.data.astype('f8')+B.header.get('BZERO',0))[1000:3048,1000:4072]/65535
        def conv(a):  # bilinear
            p=np.pad(a,1,'reflect'); K=[[1,2,1],[2,4,2],[1,2,1]]; return sum(K[i][j]*p[i:i+a.shape[0],j:j+a.shape[1]] for i in range(3) for j in range(3))
        y,x=np.indices(b.shape); Ms=[(y%2==0)&(x%2==0),(y+x)%2==1,(y%2==1)&(x%2==1)]
        rgb=np.stack([conv(b*m)/conv(m.astype('f8')) for m in Ms]).astype('<f4')
        st=fits.getdata
        J=[('SIM calibrated light, mono',cal[None]),('SIM calibrated + registered',reg[None]),('SIM debayered light, RGB',rgb)]
        with ThreadPoolExecutor(3) as ex: list(ex.map(lambda j:bench(*j),J))
    if sys.argv[1]=='sim2':
        B=fits.open(glob.glob('data/arp316/CFA/Arp316_Session2_CFA_00001.fit*')[0],do_not_scale_image_data=True)[0]; b=(B.data.astype('f8')+B.header.get('BZERO',0))[1000:2536,1000:3048]/65535
        y,x=np.indices(b.shape); rng=np.random.default_rng(1); flat=(1-0.2*(((y-768)/2000)**2+((x-1024)/2000)**2))*(1+0.01*rng.standard_normal(b.shape)); b=np.clip(b/flat,0,1).astype('f4').astype('f8')
        def conv(a): p=np.pad(a,1,'reflect'); K=[[1,2,1],[2,4,2],[1,2,1]]; return sum(K[i][j]*p[i:i+a.shape[0],j:j+a.shape[1]] for i in range(3) for j in range(3))
        Ms=[(y%2==0)&(x%2==0),(y+x)%2==1,(y%2==1)&(x%2==1)]; rgb=np.stack([conv(b*m)/conv(m.astype('f8')) for m in Ms]).astype('<f4')
        def lan(a,d,ax): k=np.arange(-2,4); w=np.sinc(k-d)*np.sinc((k-d)/3); w/=w.sum(); return sum(c*np.roll(a,-i,ax) for i,c in zip(k,w))
        bench('SIM flat-corrected + debayered',rgb); bench('SIM same + registered',np.clip(lan(lan(rgb.astype('f8'),.37,1),.61,2),0,1).astype('<f4'))
