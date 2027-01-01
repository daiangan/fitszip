"""fitszip v1: compresor sin perdida para FITS de enteros de 16 bits (prototipo).

- Conserva el archivo FITS exacto (cabecera, relleno y extensiones): descomprimir devuelve los mismos bytes.
- Si la cabecera trae BAYERPAT, separa los 4 colores del mosaico antes de comprimir.
- Usa JPEG-LS (rapido) y/o JPEG XL sin perdida (mas fuerte, mas lento) sobre cada plano.
- Imagenes que no son enteras de 16 bits: se guardan con reordenado de bytes + xz (via de reserva).

Uso:  python3 fitszip.py c fast|best entrada.fit[.gz] salida.fzp
      python3 fitszip.py d entrada.fzp salida.fit
"""
import gzip, hashlib, io, lzma, struct, sys, zlib
import numpy as np
import imagecodecs

MAGIC = b"FZP1"
JLS, JXL = 1, 2


def read_fits_bytes(path):
    raw = open(path, "rb").read()
    return gzip.decompress(raw) if raw[:2] == b"\x1f\x8b" else raw


def parse_primary(buf):
    cards, pos, end = {}, 0, False
    while not end:
        blk = buf[pos:pos + 2880]
        if len(blk) < 2880:
            raise ValueError("FITS truncado")
        for i in range(0, 2880, 80):
            c = blk[i:i + 80].decode("ascii", "replace")
            k = c[:8].strip()
            if k == "END":
                end = True
                break
            if c[8:10] == "= ":
                cards[k] = c[10:].split("/")[0].strip().strip("'").strip()
        pos += 2880
    return cards, pos


def _plane_list(u, bayer):
    if bayer and u.shape[0] % 2 == 0 and u.shape[1] % 2 == 0:
        return [np.ascontiguousarray(u[i::2, j::2]) for i in (0, 1) for j in (0, 1)], True
    return [np.ascontiguousarray(u)], False


def compress_plane(a, mode):
    cands = []
    cands.append((JLS, imagecodecs.jpegls_encode(a)))
    if mode == "best":
        cands.append((JXL, imagecodecs.jpegxl_encode(a, lossless=True, effort=7)))
    return min(cands, key=lambda c: len(c[1]))


def compress(buf, mode="best"):
    cards, hend = parse_primary(buf)
    bitpix = int(cards.get("BITPIX", 0))
    naxis = int(cards.get("NAXIS", 0))
    dims = [int(cards["NAXIS%d" % (i + 1)]) for i in range(naxis)]
    ndata = (abs(bitpix) // 8) * int(np.prod(dims)) if naxis else 0
    header = buf[:hend]
    data = buf[hend:hend + ndata]
    tail = buf[hend + ndata:]
    head_c = zlib.compress(header, 9)
    tail_c = lzma.compress(tail, preset=9) if tail else b""
    if bitpix == 16 and naxis == 2:
        h, w = dims[1], dims[0]
        u = np.frombuffer(data, dtype=">u2").astype(np.uint16).reshape(h, w) ^ np.uint16(0x8000)
        g = int(np.gcd.reduce(u.ravel().astype(np.int64)))
        g = g if g > 1 else 1
        if g > 1:
            u = (u // np.uint16(g)).astype(np.uint16)
        planes, split = _plane_list(u, "BAYERPAT" in cards)
        parts = [compress_plane(p, mode) for p in planes]
        body = b"".join(struct.pack("<BI", c, len(d)) + d for c, d in parts)
        kind, meta = 1, struct.pack("<IIBI", h, w, int(split), g)
    else:  # via de reserva
        sh = np.frombuffer(data, dtype=np.uint8)
        item = max(abs(bitpix) // 8, 1)
        sh = np.ascontiguousarray(sh.reshape(-1, item).T).tobytes() if len(sh) % item == 0 and item > 1 else bytes(data)
        body = lzma.compress(sh, preset=9)
        kind, meta = 0, struct.pack("<II", item, len(data))
    out = io.BytesIO()
    out.write(MAGIC + struct.pack("<BIII", kind, len(head_c), len(tail_c), len(meta)))
    out.write(meta + head_c + tail_c + body)
    return out.getvalue()


def decompress(blob):
    assert blob[:4] == MAGIC
    kind, hl, tl, ml = struct.unpack("<BIII", blob[4:17])
    p = 17
    meta = blob[p:p + ml]; p += ml
    header = zlib.decompress(blob[p:p + hl]); p += hl
    tail = lzma.decompress(blob[p:p + tl]) if tl else b""; p += tl
    body = blob[p:]
    if kind == 1:
        h, w, split, g = struct.unpack("<IIBI", meta)
        planes, q = [], 0
        n = 4 if split else 1
        for _ in range(n):
            c, ln = struct.unpack("<BI", body[q:q + 5]); q += 5
            d = body[q:q + ln]; q += ln
            planes.append(imagecodecs.jpegls_decode(d) if c == JLS else imagecodecs.jpegxl_decode(d))
        if split:
            u = np.empty((h, w), dtype=np.uint16)
            k = 0
            for i in (0, 1):
                for j in (0, 1):
                    u[i::2, j::2] = planes[k]; k += 1
        else:
            u = planes[0]
        if g > 1:
            u = (u.astype(np.uint32) * g).astype(np.uint16)
        data = (u ^ np.uint16(0x8000)).astype(">u2").tobytes()
    else:
        item, n = struct.unpack("<II", meta)
        sh = lzma.decompress(body)
        data = np.ascontiguousarray(np.frombuffer(sh, dtype=np.uint8).reshape(item, -1).T).tobytes() if item > 1 and len(sh) % item == 0 else sh
    return header + data + tail


if __name__ == "__main__":
    if sys.argv[1] == "c":
        buf = read_fits_bytes(sys.argv[3])
        blob = compress(buf, sys.argv[2])
        open(sys.argv[4], "wb").write(blob)
        print(len(buf), "->", len(blob), "bytes")
    else:
        open(sys.argv[3], "wb").write(decompress(open(sys.argv[2], "rb").read()))
