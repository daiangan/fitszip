import sys, io, time, numpy as np
from fits_bench import load_u16, fits_tile_size
import prototype_v0 as fitszip, hashlib
for f in sys.argv[1:]:
    u,_=load_u16(f); n=u.size; W=u.shape[1]
    g=int(np.gcd.reduce(u.ravel().astype(np.int64)))
    row=[f.split('/')[-1], f'gcd={g}']
    for lab,ct,tile in [('Rice','RICE_1',(1,W)),('Hcomp','HCOMPRESS_1',(16,W)),('GZIP2','GZIP_2',(1,W))]:
        try: row.append(f'{lab} {fits_tile_size(u,ct,tile)*8/n:.3f}')
        except Exception as e: row.append(f'{lab} n/d')
    buf=fitszip.read_fits_bytes(f)
    for mode in ('fast','best'):
        t=time.time(); b=fitszip.compress(buf,mode); te=time.time()-t
        t=time.time(); back=fitszip.decompress(b); td=time.time()-t
        ok=hashlib.sha256(buf).digest()==hashlib.sha256(back).digest()
        row.append(f'fitszip-{mode} {len(b)*8/n:.3f} ({te:.0f}s/{td:.0f}s ok={ok})')
    print(' | '.join(row), flush=True)
