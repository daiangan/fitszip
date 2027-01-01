import sys, time, hashlib
from prototype_v0 import read_fits_bytes, compress, decompress
path, mode = sys.argv[1], sys.argv[2]
buf = read_fits_bytes(path)
t = time.time(); blob = compress(buf, mode); te = time.time() - t
t = time.time(); back = decompress(blob); td = time.time() - t
ok = hashlib.sha256(buf).digest() == hashlib.sha256(back).digest()
n = (len(buf)) // 2
print(f"{path.split('/')[-1]} modo={mode}: {len(buf)} -> {len(blob)} B  ({len(blob)*8/n:.3f} bpp)  comp {te:.1f}s  desc {td:.1f}s  bit-a-bit={ok}")
