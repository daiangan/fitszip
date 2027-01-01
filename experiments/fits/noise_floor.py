"""Distance to the limit on synthetic images whose entropy is known: a smooth sky plus white Gaussian or Poisson noise.
The mean of each pixel is known, so the ideal size is the sum of -log2 P(value | mean). usage: noise_floor.py"""
import os, math, subprocess, tempfile, numpy as np, imagecodecs as ic
ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..")); T = lambda n: os.path.join(ROOT, n)
N = 2048; rng = np.random.default_rng(7); y, x = np.mgrid[:N, :N] / N
erf = np.vectorize(math.erf)
def gauss(mu, s):
    v = np.rint(mu + rng.normal(0, s, mu.shape)); a, b = ((v - .5 - mu) / s / 2**.5, (v + .5 - mu) / s / 2**.5)
    i = rng.integers(0, v.size, 200_000); p = .5 * (erf(b.ravel()[i]) - erf(a.ravel()[i])); return v, -np.log2(p).mean()
def poisson(mu):
    v = rng.poisson(mu).astype(float); i = rng.integers(0, v.size, 200_000); k, m = v.ravel()[i], mu.ravel()[i]
    return v, -((k * np.log(m) - m - np.vectorize(math.lgamma)(k + 1)) / math.log(2)).mean()
sky = 1000 + 300 * x + 200 * np.sin(3 * y)
print(f"{'image':22s} {'ideal':>7s} {'fast':>14s} {'max':>14s} {'best fpack':>18s} {'JPEG XL e7':>14s}   bits per pixel, excess over the ideal")
for name, (v, h) in {"Gaussian, sigma 2": gauss(sky, 2), "Gaussian, sigma 10": gauss(sky, 10), "Gaussian, sigma 50": gauss(sky, 50), "Poisson": poisson(sky)}.items():
    with tempfile.TemporaryDirectory() as D:
        f, z = os.path.join(D, "a.fits"), os.path.join(D, "z"); q = v.astype(np.uint16)
        c = ["SIMPLE  =                    T", f"BITPIX  = {16:>20}", f"NAXIS   = {2:>20}", f"NAXIS1  = {N:>20}", f"NAXIS2  = {N:>20}", f"BZERO   = {32768:>20}", f"BSCALE  = {1:>20}", "END"]
        d = (q ^ 0x8000).astype(">u2").tobytes(); open(f, "wb").write("".join(f"{s:<80}" for s in c).encode().ljust(2880) + d + bytes(-len(d) % 2880))
        def size(*a): subprocess.run(a, check=True, capture_output=True); s = os.path.getsize(z); os.remove(z); return s
        r = [size(T("target/release/fitszip.exe"), "c", f, z), size(T("target/release/fitszip.exe"), "c", "--max", f, z)]
        fp = {m: size(T("tools/fpack.exe"), *o, "-C", "-O", z, f) for m, o in {"rice": ["-r"], "hcomp": ["-h"], "ricew": ["-r", "-w"], "hcompw": ["-h", "-w"], "g2w": ["-g2", "-w"]}.items()}; b = min(fp, key=fp.get)
        s = lambda n: f"{n*8/N/N:6.3f} {100*(n*8/N/N/h-1):+5.1f}%"
        print(f"{name:22s} {h:7.3f} {s(r[0]):>14s} {s(r[1]):>14s} {b + ' ' + s(fp[b]):>18s} {s(len(ic.jpegxl_encode(q, lossless=True, effort=7))):>14s}", flush=True)
