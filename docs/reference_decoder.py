# Unlike the rest of fitszip, this file is under the MIT licence, so that anyone can always recover their files.
#
# MIT License
#
# Copyright (c) 2027 Daian Gan
#
# Permission is hereby granted, free of charge, to any person obtaining a copy
# of this software and associated documentation files (the "Software"), to deal
# in the Software without restriction, including without limitation the rights
# to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
# copies of the Software, and to permit persons to whom the Software is
# furnished to do so, subject to the following conditions:
#
# The above copyright notice and this permission notice shall be included in all
# copies or substantial portions of the Software.
#
# THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
# IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
# FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
# AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
# LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
# OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
# SOFTWARE.

"""Reference decoder for the fitszip format, written from FORMAT.md. It favours clarity over speed (minutes per megapixel).
usage: reference_decoder.py FILE.fzip [OUT]      without OUT, only verifies. Needs numpy."""
import sys, struct, zlib, hashlib
import numpy as np
np.seterr(all="ignore")
M32 = 0xFFFFFFFF
f32 = np.float32

class Reader:
    def __init__(s, b): s.b, s.p = b, 0
    def take(s, n):
        if s.p + n > len(s.b): raise ValueError("unexpected end of data")
        s.p += n; return s.b[s.p - n:s.p]
    def get(s, f): v = struct.unpack("<" + f, s.take(struct.calcsize("<" + f))); return v[0] if len(v) == 1 else v
    def blob(s): return s.take(s.get("I"))
    def rest(s): return s.take(len(s.b) - s.p)
    def more(s): return s.p < len(s.b)
    def varint(s):
        v = n = 0
        while True:
            c = s.get("B"); v |= (c & 127) << n; n += 7
            if c < 128: return v

class RangeDecoder:  # 7.1
    def __init__(s, b): s.b, s.p, s.range, s.code = b, 1, M32, 0; s.code = sum(s.next() << k for k in (24, 16, 8, 0))
    def next(s): c = s.b[s.p] if s.p < len(s.b) else 0; s.p += 1; return c
    def decode(s, p0):
        bound = (s.range >> 16) * p0
        if s.code < bound: bit = 0; s.range = bound
        else: bit = 1; s.code -= bound; s.range -= bound
        while s.range < 1 << 24: s.range = s.range << 8 & M32; s.code = (s.code << 8 | s.next()) & M32
        return bit
    def model(s, table, key, i, j):  # 7.2
        a, b = table.get(key, (32768, 32768))
        bit = s.decode(min(max((a + b) >> 1, 64), 65471))
        table[key] = (a - (a >> i), b - (b >> j)) if bit else (a + ((65535 - a) >> i), b + ((65535 - b) >> j))
        return bit

class Bits:  # 7.3
    def __init__(s, b): s.v, s.n = int.from_bytes(b, "little"), 0
    def get(s, n): v = s.v >> s.n & ((1 << n) - 1); s.n += n; return v
class Bits64(Bits):  # the same, without one huge integer
    def __init__(s, b): s.b, s.n = b, 0
    def get(s, n): a = s.n >> 3; v = int.from_bytes(s.b[a:a + 8], "little") >> (s.n & 7) & ((1 << n) - 1); s.n += n; return v

def bands(h, B): n = max(1, (h + B // 2) // B); return [(h * i // n, h * (i + 1) // n) for i in range(n)]
def LG(v):
    if v < 4: return v
    b = v.bit_length() - 1; return 4 * (b - 1) + (v >> (b - 2) & 3)
def unshuffle(s, es):
    n = len(s) // es; a = np.frombuffer(s[:n * es], np.uint8).reshape(es, n).T.tobytes(); return a + s[n * es:]
def layout(l, w, h, np_):
    """(W, H, P) and, for every sample in image order, its position in the planes."""
    z, y, x = np.mgrid[:np_, :h, :w]
    if l == 0: return (w, h, np_), ((z * h + y) * w + x).ravel()
    if l == 1: return (w // 2, h // 2, 4 * np_), (((4 * z + 2 * (y % 2) + x % 2) * (h // 2) + y // 2) * (w // 2) + x // 2).ravel()
    if l == 2: return (h, np_, w), ((x * np_ + z) * h + y).ravel()
    raise ValueError("unknown layout")

# ---- section 8
NB = [(0,-1),(0,-2),(0,-3),(-1,-2),(-1,-1),(-1,0),(-1,1),(-1,2),(-2,-1),(-2,0),(-2,1),(-3,0)]
def fast_plane(b):
    r = Reader(b); W, H, vmax = r.get("3I"); wt = r.get("13i"); T = r.get("15I"); Q = r.get("7I"); rc = RangeDecoder(r.blob())
    d = [[0] * W for _ in range(H)]; A = [[0] * W for _ in range(H)]; un, ma, sg = {}, {}, {}
    for y in range(H):
        for x in range(W):
            s = wt[12] + 32768
            for c, (dy, dx) in zip(wt, NB):
                yy, xx = max(y + dy, 0), min(max(x + dx, 0), W - 1)
                s += c * ((d[y][x - 1] if x else 0) if yy == y and xx >= x else d[yy][xx])
            p = min(max(s >> 16, 0), vmax)
            e = (A[y][x-1] if x else 0) + ((A[y-1][x] + (A[y-1][x-1] if x else 0) + (A[y-1][x+1] if x + 1 < W else 0)) if y else 0)
            ctx = 8 * sum(p >= t for t in T) + sum(e >= t for t in Q)
            S = lambda v: 0 if v < p else 1 if v == p else 2
            sc = 3 * (S(d[y][x-1]) if x else 1) + (S(d[y-1][x]) if y else 1)
            k = 0
            while k < 16 and rc.model(un, (ctx, k), 4, 7): k += 1
            v = 0
            if k:
                v = 1; first = 0
                for i in range(k - 1):
                    if i < 2: bit = rc.model(ma, (ctx, k, 0 if i == 0 else 1 + first), 4, 7)
                    else: bit = rc.decode(32768)
                    if i == 0: first = bit
                    v = 2 * v + bit
                if rc.model(sg, (sc, min(k, 4)), 4, 7): v = -v
            d[y][x] = (p + v) & 0xFFFF; A[y][x] = min(abs(v), 65535)
    return np.array(d, np.uint16).ravel()

# ---- section 9
def tables():
    def exp(x):
        y = x / 1024; s = t = 1.0
        for i in range(1, 12): t = t * y / i; s += t
        for _ in range(10): s *= s
        return s
    sq = lambda x: 1 / (1 + exp(-x))
    st = []
    for i in range(4096):
        a, b = -12.0, 12.0
        for _ in range(40):
            m = (a + b) * 0.5
            if sq(m) < (i + 0.5) / 4096: a = m
            else: b = m
        st.append((a + b) * 0.5)
    t = np.array(st, "<f4"), np.array([sq((i - 768) / 64) for i in range(1538)], "<f4"), np.array([max(327680 // (10 * n + 16), 32) for n in range(1024)], "<i4")
    assert hashlib.sha256(b"".join(x.tobytes() for x in t)).hexdigest().startswith("8a85ca01947acf61")
    return t
TABLES = None
TAPS = [(dy, dx) for dy in range(-5, 1) for dx in range(-5, 6) if dy * dy + dx * dx <= 26 and (dy < 0 or dx < 0)]
def sgl(v): return struct.unpack("<f", struct.pack("<f", v))[0]  # one +, - or * of f32 done in f64 and rounded here equals the f32 operation
def max_plane(b, W, H):
    global TABLES
    if TABLES is None: a, q, r = tables(); TABLES = a.tolist(), q.tolist(), r.tolist()
    STRETCH, SQUASH, RATE = TABLES
    r = Reader(b); wt = r.get("45f"); T = r.get("23H"); rc = RangeDecoder(r.blob()); raw = Bits64(r.rest())
    tab = np.zeros((6, 12), f32)
    for c, (dy, dx) in zip(wt, TAPS): tab[dy + 5, dx + (5 if dy else 8)] = c
    above, left, bias = tab[:5].reshape(15, 4), tab[5, :8].reshape(2, 4), f32(wt[44])
    buf = np.zeros((H + 5, W + 16), f32); out = np.zeros((H, W), np.uint16)
    R = [[0] * (W + 6) for _ in range(4)]  # rows y, y-1, y-2, y-3; column x is at x + 3
    cnt = [{}, {}, {}, {}]; mw = [[0.25] * 4 for _ in range(131)]
    def mixed(ctx, node):
        w = mw[node]; cs = [cnt[i].get((ctx[i], node), (1 << 21, 0)) for i in range(4)]
        x = [STRETCH[c[0] >> 10] for c in cs]; s = 0.0
        for i in range(4): s = sgl(s + sgl(w[i] * x[i]))
        u = sgl(sgl(min(max(s, sgl(-11.9)), sgl(11.9)) + 12) * 64); j = int(u); f = sgl(u - j)
        p = sgl(SQUASH[j] + sgl(sgl(SQUASH[j + 1] - SQUASH[j]) * f))
        bit = rc.decode(65536 - min(max(int(sgl(p * 65536)), 24), 65512))
        err = sgl((sgl(1 - p) if bit else -p) * sgl(0.0007)); goal = 65535 if bit else 0
        for i in range(4):
            w[i] = sgl(w[i] + sgl(err * x[i])); q, n = cs[i]
            cnt[i][ctx[i], node] = q + (((goal - (q >> 6)) * RATE[n]) >> 9), min(n + 1, 999)
        return bit
    for y in range(H):
        row = buf[y + 5]
        if y: row[:8] = buf[y + 4, 8]
        R[0][:3] = [R[1][3]] * 3
        for x in range(W):
            X = x + 8
            if y < 5: mu = row[X - 1] if x or not y else buf[y + 4, X]
            else:
                v = np.concatenate([np.zeros((1, 4), f32), buf[y:y + 5, X - 5:X + 7].reshape(15, 4) * above, row[X - 8:X].reshape(2, 4) * left])
                a = np.add.accumulate(v, axis=0, dtype=f32)[-1]; mu = bias + ((a[0] + a[1]) + (a[2] + a[3]))
            mu = f32(0) if np.isnan(mu) else min(max(mu, f32(0)), f32(65535)); q = int(f32(mu * f32(64)) + f32(0.5))
            base, fr = q >> 6, q >> 4 & 3
            R0, R1, R2, R3 = R; i = x + 3
            near = 2 * (R0[i-1] + R1[i]) + R0[i-2] + R1[i-1] + R1[i+1] + R2[i]
            wide = (sum(R1[x:x+7]) + sum(R2[x:x+7]) + sum(R3[x:x+7]) + sum(R0[x:x+3])) & M32
            l = sum(t <= base for t in T); lw = LG(wide)
            ctx = 4 * min(LG(near), 127) + fr, l, 4 * min(lw, 127) + fr, 43 * (l // 3) + min(lw // 3, 42)
            up = mixed(ctx, 0); o = 1 if up else 66; k = 0
            while k < 16 and mixed(ctx, o + k): k += 1
            d = 1; n = o + 17 + 3 * (k - 1)
            if k >= 1: b1 = mixed(ctx, n); d = 2 + b1
            if k >= 2: d = 2 * d + mixed(ctx, n + 1 + b1)
            if k > 2: d = d << (k - 2) | raw.get(k - 2)
            v = (base + d if up else base - d + 1) & 0xFFFF
            out[y, x] = v; row[X] = v; R0[i] = abs(64 * v - q)
        row[W + 8:] = row[W + 7]; R[0][W + 3:] = [R[0][W + 2]] * 3; R = [R[3], R[0], R[1], R[2]]
    return out.ravel()

# ---- section 5
OWN = [(dy, dx) for dy in (-3, -2, -1) for dx in range(-3, 4)] + [(0, -3), (0, -2), (0, -1)]
REF = [(dy, dx) for dy in (-1, 0, 1) for dx in (-1, 0, 1)]
def dot(buf, y, x, nb, w):
    v = [float(buf[y + dy, x + dx]) * c for (dy, dx), c in zip(nb, w)]; s = [0.0] * 4; n = len(v) // 4 * 4
    for i in range(n): s[i % 4] += v[i]
    t = (s[0] + s[1]) + (s[2] + s[3])
    for c in v[n:]: t += c
    return t
def fbits(x): return struct.unpack("<I", struct.pack("<f", x))[0]
def ffrom(b): return struct.unpack("<f", struct.pack("<I", b))[0]
def float_data(b, W, H, P, mask=None):
    """Samples as u32 bit patterns, in the order of the planes."""
    r = Reader(b); e = r.get("B"); exc = Reader(zlib.decompress(r.blob())); bs = bands(H, 512)
    parts = [r.take(n) for n in [r.get("Q") for _ in bs]]
    T = (151 - e) << 23; up, down = 2.0 ** e, 2.0 ** -e
    def fwd(x): b = fbits(x); m = b & 0x7FFFFFFF; a = int(ffrom(m) * up + 0.5) if m < T else m - T + (1 << 24); return -a if b >> 31 else a
    def inv(v): a = abs(v); m = fbits(sgl(a * down)) if a < 1 << 24 else (a - (1 << 24) + T) & M32; return m | (0x80000000 if v < 0 else 0)
    out = np.zeros((P, H, W), np.uint32); mask = None if mask is None else mask.reshape(P, H, W)
    for (y0, y1), part in zip(bs, parts):
        r = Reader(part); done = []
        for z in range(P):
            nc = r.get("B"); assert nc <= len(done); wt = r.get(f"{25 + 9 * nc}d"); th = r.get("7f"); rc = RangeDecoder(r.blob()); raw = Bits64(r.blob())
            h = y1 - y0; buf = np.zeros((h + 4, W + 6), f32); mk = mask[z, y0:y1] if mask is not None else None
            R1, R2 = [0] * (W + 4), [0] * (W + 4); cl, ma, sg = {}, {}, {}
            for y in range(h):
                Y = y + 3; row = buf[Y]
                if y: row[:3] = buf[Y - 1, 3]
                R0 = [R1[2]] * 2 + [0] * (W + 2)
                for x in range(W):
                    X = x + 3; i = x + 2
                    if mk is not None and mk[y, x]:
                        row[X] = buf[Y - 1, X] if y and (x == 0 or not mk[y - 1, x]) else row[X - 1] if x else 0
                        R0[i] = (R0[i - 1] + R1[i]) // 2; continue
                    if y < 3: p = float(row[X - 1] if x or not y else buf[Y - 1, X])
                    else:
                        s = wt[-1] + dot(buf, Y, X, OWN, wt)
                        for c in range(nc): s += dot(done[c], Y, X, REF, wt[24 + 9 * c:])
                        m = 3.4028234663852886e38; p = s if s != s else sgl(min(max(s, -m), m))
                    lg = min(LG(2 * (R0[i-1] + R1[i]) + R0[i-2] + R1[i-1] + R1[i+1] + R2[i]), 143); lev = sum(p >= t for t in th)
                    S = lambda v: 0 if v < p else 1 if v == p else 2
                    sc = 3 * S(float(row[X - 1])) + S(float(buf[Y - 1, X]))
                    node = 1
                    for _ in range(6): node = 2 * node + rc.model(cl, (lg, lev, node), 5, 8)
                    k = node - 64; v = 0
                    if k:
                        v = 1; left = k - 1; node = 1
                        while left and node < 4: left -= 1; bit = rc.model(ma, (lg, k, node), 5, 8); node = 2 * node + bit; v = 2 * v + bit
                        while left: n = min(left, 24); left -= n; v = v << n | raw.get(n)
                        if rc.model(sg, sc, 5, 8): v = -v
                    R0[i] = min(abs(v), M32); b_ = inv(fwd(p) + v); out[z, y0 + y, x] = b_; q = ffrom(b_); row[X] = q if abs(q) < float("inf") else 0
                row[W + 3:] = row[W + 2]; R0[W + 2] = R0[W + 3] = R0[W + 1]; R2, R1 = R1, R0
            ref = buf; ref[3:h + 3, :3] = ref[3:h + 3, 3:4]; ref[3:h + 3, W + 3:] = ref[3:h + 3, W + 2:W + 3]; ref[2] = ref[3]; ref[h + 3] = ref[h + 2]
            done = (done + [ref])[-2:]
    out = out.ravel(); i = 0
    while exc.more(): i += exc.varint(); out[i] = struct.unpack(">I", exc.take(4))[0]
    return out

# ---- sections 4 and 5
def holes(r, P):
    r = Reader(zlib.decompress(r.blob())); res = []
    for _ in range(P):
        last, l = 0, []
        for _ in range(r.get("I")):
            while True:
                d = r.get("B"); last += d
                if d < 255: break
            l.append(last)
        res.append(np.setdiff1d(np.arange(65536), l))  # new code -> old code
    return res
def max_data(b, W, H, P):
    r = Reader(b); hl = holes(r, P); bs = bands(H, 512); ln = [r.get("I") for _ in range(P * len(bs))]
    pc = [max_plane(r.take(n), W, bs[i % len(bs)][1] - bs[i % len(bs)][0]) for i, n in enumerate(ln)]
    return np.concatenate([hl[i // len(bs)][p] for i, p in enumerate(pc)])
def add_exceptions(k, b):
    if b:
        r = Reader(zlib.decompress(b)); i = 0
        while r.more(): i += r.varint(); k[i] = (k[i] + r.get("H")) & 0xFFFF
    return k
def ints(r):
    l = r.get("B"); w, h, n, g, c = r.get("5I"); exc = r.blob(); coder = r.get("B"); (W, H, P), pos = layout(l, w, h, n)
    if coder == 0: hl = holes(r, P); nb = len(bands(H, 1024)); q = np.concatenate([hl[i // nb][fast_plane(r.blob())] for i in range(P * nb)])
    elif coder == 1: q = max_data(r.rest(), W, H, P)
    elif coder == 2: q = float_data(r.rest(), W, H, P).astype("<u4").view("<f4").astype(np.int64)
    else: raise ValueError("unknown coder")
    return add_exceptions((q[pos].astype(np.int64) * g + c) & 0xFFFF, exc)
def floats(r, mask):
    l = r.get("B"); w, h, n = r.get("3I"); (W, H, P), pos = layout(l, w, h, n); m = None
    if mask is not None: m = np.zeros(len(mask), np.uint8); m[pos] = mask
    return float_data(r.rest(), W, H, P, m)[pos]

# ---- sections 3 and 6
def be(a, t): return np.asarray(a).astype(t).tobytes()
def block(b, mask=None):
    r = Reader(b); t = r.get("B"); as64 = lambda u: u.astype("<u4").view("<f4").astype(np.float64)
    if t == 0: es = r.get("I"); return unshuffle(zlib.decompress(r.rest()), es)
    if t == 1: return be(ints(r) ^ 0x8000, ">u2")
    if t == 2: return be(ints(r), "u1")
    if t == 3:
        base, s = r.get("iB"); exc = Reader(zlib.decompress(r.blob())); low = Bits64(r.blob()); k = ints(r); i = 0
        v = base + (k << s) + np.array([low.get(s) for _ in k], np.int64)
        while exc.more(): i += exc.varint(); v[i] = exc.get("i")
        return be(v, ">i4")
    if t == 4: es, e, base = r.get("BBq"); return be((ints(r) + base).astype(np.float64) * 2.0 ** -e, f">f{es}")
    if t == 5: return be(floats(r, mask), ">u4")
    if t == 6: return be(as64(floats(r, mask)), ">f8")
    if t == 7:
        exc = Reader(zlib.decompress(r.blob())); low = np.frombuffer(unshuffle(zlib.decompress(r.blob()), 4), ">u4"); f = floats(r, mask); i = 0
        v = as64(f).view(np.uint64).copy(); v[slice(None) if mask is None else mask == 0] |= low.astype(np.uint64)
        while exc.more(): i += exc.varint(); v[i] = exc.get("Q")
        return be(v, ">u8")
    if t == 8: return be(as64(floats(r, mask)), ">i4")
    if t == 9:
        es, n = r.get("BB"); val = [r.get("Q") for _ in range(n)]; w, cnt = r.get("IQ"); rc = RangeDecoder(r.blob()); m = [0] * cnt; tab = {}
        for i in range(cnt):
            x = i % w; a = lambda ok, o: m[i - o] if ok else 0; up = i >= w
            c = a(x > 0, 1) | a(up, w) << 2 | a(up and x + 1 < w, w - 1) << 4 | a(up and x > 0, w + 1) << 6 | a(x > 1, 2) << 8 | a(i >= 2 * w, 2 * w) << 10
            hi = rc.model(tab, (c, 1), 5, 8); m[i] = 2 * hi + rc.model(tab, (c, 2 + hi), 5, 8)
        m = np.array(m, np.uint8); o = np.frombuffer(block(r.rest(), m), f">u{es}").copy()
        for i, v in enumerate(val): o[m == i + 1] = v & (1 << 8 * es) - 1
        return o.tobytes()
    if t == 10: es = r.get("B"); tab = np.frombuffer(unshuffle(zlib.decompress(r.blob()), es), f">u{es}"); return tab[ints(r)].tobytes()
    if t == 11: base = r.get("q"); v = np.frombuffer(block(r.rest()), ">i4").astype(np.int64); return be(v + np.int64(base), ">i8")
    raise ValueError("unknown block type")

def body(b, old=False):  # sections 2 and 10
    r = Reader(b); mode = r.get("B")
    if mode == 0: return zlib.decompress(r.rest())
    if mode == 4:
        l = [(r.get("Q"), r.blob()) for _ in range(r.get("I"))]; other = Reader(zlib.decompress(r.rest())); o = []
        for gap, c in l: o += [other.take(gap), block(c)]
        return b"".join(o) + other.rest()
    if mode not in (1, 2, 3): raise ValueError("unknown mode")
    if mode != 2: r.get("I")
    head, tail = zlib.decompress(r.blob()), zlib.decompress(r.blob()); w, h = r.get("2I")
    if mode == 2: n = r.get("I"); return head + be(float_data(r.rest(), w, h, n), ">u4") + tail
    n, g, c = r.get("BII"); exc = b"" if old else r.blob(); (W, H, P), pos = layout(1 if n == 4 else 0, w, h, 1)
    q = np.concatenate([fast_plane(r.blob()) for _ in range(P)]) if mode == 1 else max_data(r.rest(), W, H, P)
    return head + be(add_exceptions((q[pos].astype(np.int64) * g + c) & 0xFFFF, exc) ^ 0x8000, ">u2") + tail
def decompress(b):
    if b[:4] in (b"FQ01", b"FQ02"): return body(b[4:], b[:4] == b"FQ01")
    if b[:4] != b"FSQ3": raise ValueError("not a fitszip file")
    if zlib.crc32(b[:-4]) != struct.unpack("<I", b[-4:])[0]: raise ValueError("CRC-32 mismatch")
    o = body(b[4:-44])
    if struct.pack("<Q", len(o)) != b[-12:-4] or hashlib.sha256(o).digest() != b[-44:-12]: raise ValueError("SHA-256 mismatch")
    return o

if __name__ == "__main__":
    data = decompress(open(sys.argv[1], "rb").read()); print(len(data), "bytes, sha256", hashlib.sha256(data).hexdigest())
    if len(sys.argv) > 2: open(sys.argv[2], "wb").write(data)
