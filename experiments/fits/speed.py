"""Speed on one 16-bit FITS: best of N runs. External programs: wall time including disk (cached) and start-up.
fitszip: its own compress/decompress times (the CLI also verifies). Library codecs: in memory."""
import sys, os, re, time, subprocess, tempfile, shutil, lzma, bz2
import numpy as np, imagecodecs as ic
from astropy.io import fits
src = sys.argv[1]; N = 3; T = tempfile.mkdtemp(); f = os.path.join(T, "a.fits"); shutil.copy(src, f)
raw = open(f, "rb").read(); S = len(raw)
print(f"{S/1e6:.1f} MB, {os.cpu_count()} logical CPUs, best of {N}")
def show(n, size, c, d): print(f"{n:28s} {size/1e6:6.2f} MB {100*size/S:5.1f}%  comp {c:6.2f}s {S/1e6/c:6.0f} MB/s  decomp {d:5.2f}s {S/1e6/d:6.0f} MB/s", flush=True)
def tm(fn, n=N):
    b = 1e9
    for _ in range(n): t = time.perf_counter(); r = fn(); b = min(b, time.perf_counter() - t)
    return b, r
def run(a): subprocess.run(a, check=True, capture_output=True)
z, o = f + ".fz", os.path.join(T, "o.fits")
for n, fl in (("fpack Rice", ["-r"]), ("fpack Hcompress", ["-h"]), ("fpack Hcompress whole", ["-h", "-w"]), ("fpack GZIP2 whole", ["-g2", "-w"])):
    def c():
        if os.path.exists(z): os.remove(z)
        run([os.path.abspath("tools/fpack.exe"), *fl, f])
    def d():
        if os.path.exists(o): os.remove(o)
        run([os.path.abspath("tools/funpack.exe"), "-O", o, z])
    a, _ = tm(c); b, _ = tm(d)
    assert np.array_equal(fits.getdata(o), fits.getdata(f)); show(n, os.path.getsize(z), a, b)
for n, e in (("fitszip", []), ("fitszip --max", ["--max"])):
    q = os.path.join(T, "o.fq"); C = D = 1e9
    for _ in range(N):
        s = subprocess.run([os.path.abspath("target/release/fitszip.exe"), "c", *e, f, q], check=True, capture_output=True, text=True); s = s.stdout + s.stderr
        assert "roundtrip OK" in s
        x = re.search(r"\bcompress ([\d.]+)s\s+decompress ([\d.]+)s", s); C = min(C, float(x[1])); D = min(D, float(x[2]))
    show(n, os.path.getsize(q), C, D)
def lib(n, enc, dec, k=N):
    a, r = tm(enc, k); b, v = tm(lambda: dec(r)); assert (v == raw if isinstance(v, bytes) else np.array_equal(v, img)); show(n, len(r), a, b)
lib("zstd 6 (1 thread)", lambda: ic.zstd_encode(raw, level=6), lambda r: bytes(ic.zstd_decode(r)))
lib("zstd 19 (1 thread)", lambda: ic.zstd_encode(raw, level=19), lambda r: bytes(ic.zstd_decode(r)), 1)
lib("xz 6 (1 thread)", lambda: lzma.compress(raw), lzma.decompress, 1)
u = (fits.getdata(f).astype(np.int32)).astype(np.uint16); img = np.stack([u[i::2, j::2] for i in (0, 1) for j in (0, 1)]) if "--bayer" in sys.argv else u[None]
w = lambda r: np.stack([ic.jpegxl_decode(p, numthreads=4) for p in r])
class L(list):
    def __len__(s): return sum(len(p) for p in s)
lib("bzip2 9 (1 thread)", lambda: bz2.compress(raw), bz2.decompress, 1)
lib("JPEG XL e7 (4 thr)", lambda: L(ic.jpegxl_encode(p, lossless=True, effort=7, numthreads=4) for p in img), w, 1)
shutil.rmtree(T)
