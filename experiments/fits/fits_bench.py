"""Medicion de compresion sin perdida de FITS enteros de 16 bits con distintos metodos."""
import sys, os, io, gzip, lzma, time, json
import numpy as np
from astropy.io import fits
import imagecodecs

def load_u16(path):
    with fits.open(path, do_not_scale_image_data=True) as h:
        hd = h[0]; a = hd.data; bz = hd.header.get('BZERO', 0)
        bayer = hd.header.get('BAYERPAT')
        if a.dtype.kind == 'i' and bz == 32768:
            u = (a.astype(np.int32) + 32768).astype(np.uint16)
        elif a.dtype.kind == 'i':
            u = a.astype(np.int16).view(np.uint16) if a.min() < 0 else a.astype(np.uint16)
        else:
            raise ValueError('no entero')
    return np.ascontiguousarray(u), bayer

def planes(u):
    return [u[0::2, 0::2], u[0::2, 1::2], u[1::2, 0::2], u[1::2, 1::2]]

def shuffle16(u):
    b = u.reshape(-1).view(np.uint8).reshape(-1, 2)
    return np.ascontiguousarray(b.T).tobytes()

def timed(f):
    t = time.time(); r = f(); return r, round(time.time() - t, 1)

def fits_tile_size(u, ctype, tile):
    from astropy.io.fits import CompImageHDU, PrimaryHDU, HDUList
    hdu = CompImageHDU(data=u, compression_type=ctype, tile_shape=tile)
    b = io.BytesIO(); HDUList([PrimaryHDU(), hdu]).writeto(b)
    return len(b.getvalue())

def noise_floor_bits(plane):
    """Estimacion del piso de ruido gaussiano (bits/pixel) en un plano de un solo color."""
    x = plane.astype(np.float64)
    c = x[1:-1, 1:-1]
    nb = (x[:-2, 1:-1] + x[2:, 1:-1] + x[1:-1, :-2] + x[1:-1, 2:]) / 4
    r = c - nb
    B = 16
    h, w = (r.shape[0] // B) * B, (r.shape[1] // B) * B
    rb = r[:h, :w].reshape(h // B, B, w // B, B).transpose(0, 2, 1, 3).reshape(-1, B * B)
    med = np.median(rb, axis=1, keepdims=True)
    mad = np.median(np.abs(rb - med), axis=1) * 1.4826
    sig = mad / np.sqrt(1.25)
    hb = np.log2(np.maximum(sig, 0.3) * np.sqrt(2 * np.pi * np.e))
    return float(np.mean(np.maximum(hb, 0.0)))

def run(path, name, cfa, quick=False):
    u, bayer = load_u16(path)
    n = u.size
    out = {'name': name, 'shape': list(u.shape), 'raw': n * 2, 'dtype': 'uint16', 'bayer': bayer}
    bpp = lambda s: round(s * 8 / n, 3)
    res = {}
    W = u.shape[1]
    # --- metodos tipo FITS (fpack)
    for label, ctype, tile in [('fpack Rice', 'RICE_1', (1, W)), ('fpack GZIP2', 'GZIP_2', (1, W)),
                               ('fpack Hcompress', 'HCOMPRESS_1', (16, W))]:
        if quick and ctype != 'RICE_1': continue
        try:
            s, t = timed(lambda: fits_tile_size(u, ctype, tile)); res[label] = (s, t)
        except Exception as e:
            res[label] = (None, str(e)[:60])
    raw = u.tobytes()
    s, t = timed(lambda: len(gzip.compress(raw, 9))); res['gzip -9 (archivo)'] = (s, t)
    sh = shuffle16(u)
    s, t = timed(lambda: len(imagecodecs.zstd_encode(sh, level=19))); res['zstd 19 + shuffle'] = (s, t)
    if not quick:
        s, t = timed(lambda: len(lzma.compress(sh, preset=9))); res['xz 9 + shuffle'] = (s, t)
    # --- codecs de imagen
    def jls(a):
        e = imagecodecs.jpegls_encode(a); assert np.array_equal(imagecodecs.jpegls_decode(e), a); return len(e)
    def jxl(a, eff):
        e = imagecodecs.jpegxl_encode(a, lossless=True, effort=eff); assert np.array_equal(imagecodecs.jpegxl_decode(e), a); return len(e)
    s, t = timed(lambda: jls(u)); res['JPEG-LS (mosaico)'] = (s, t)
    s, t = timed(lambda: jxl(u, 7)); res['JPEG XL e7 (mosaico)'] = (s, t)
    if cfa:
        P = [np.ascontiguousarray(p) for p in planes(u)]
        s, t = timed(lambda: sum(jls(p) for p in P)); res['JPEG-LS (4 planos)'] = (s, t)
        s, t = timed(lambda: sum(jxl(p, 7) for p in P)); res['JPEG XL e7 (4 planos)'] = (s, t)
        if not quick:
            s, t = timed(lambda: sum(jxl(p, 9) for p in P)); res['JPEG XL e9 (4 planos)'] = (s, t)
        out['floor_bpp'] = round(float(np.mean([noise_floor_bits(p) for p in P])), 3)
    else:
        out['floor_bpp'] = round(noise_floor_bits(u), 3)
    out['results'] = {k: {'bytes': v[0], 'bpp': bpp(v[0]) if v[0] else None, 'sec': v[1]} for k, v in res.items()}
    return out

if __name__ == '__main__':
    path, name, cfa = sys.argv[1], sys.argv[2], sys.argv[3] == '1'
    quick = len(sys.argv) > 4 and sys.argv[4] == 'q'
    o = run(path, name, cfa, quick)
    json.dump(o, open(f'res_{name}.json', 'w'), indent=1)
    print(name, o['shape'], 'piso ruido ~', o['floor_bpp'], 'bpp')
    for k, v in o['results'].items(): print(f"  {k:26s} {v['bpp']} bpp  ({v['sec']} s)")
