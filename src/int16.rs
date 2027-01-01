//! Coder for 16-bit samples (after lattice removal and Bayer split): mode 3.
//!
//! Codes that the camera never produces are removed first (see `find_holes`). Each plane is cut into independent row bands. A pixel is predicted with an L1-fitted linear filter over a
//! causal half disc; the prediction keeps 6 fractional bits. The value is binarised around floor(prediction)
//! (side, magnitude class, mantissa) and every modelled bit is coded with a logistic mix of four adaptive
//! probabilities, each selected by a different context (local error energy, wide energy, brightness, ...).
//! Everything the decoder must reproduce uses integers or f32/f64 +,-,* in a fixed order; the logistic tables
//! are built from the same operations, never from libm, so streams are portable between platforms.
use crate::{float::{bands, fit, parallel, BitReader, BitWriter}, io::{put_blob, unzl, wr32, zl, Reader, Res, BAD}, rc};
use std::sync::OnceLock;

const PAD: usize = 5; // rows above
const PX: usize = 8; // columns on each side
const LANE: usize = 12;
const SAMPLES: usize = 40_000;
const NQ: usize = 24;
const NIN: usize = 4;
const SIDE: usize = 17 + 16 * 3;
const NODES: usize = 1 + 2 * SIDE;
const SIZES: [usize; NIN] = [128 * 4, NQ, 128 * 4, 8 * 43];
const RATE_LIMIT: u32 = 1000;
const LEARN: f32 = 0.0007;

fn taps() -> Vec<(isize, isize)> {
    let r = PAD as isize;
    let mut t = Vec::new();
    for dy in -r..=0 { for dx in -r..=r { if (dy < 0 || dx < 0) && dy * dy + dx * dx <= 26 { t.push((dy, dx)); } } }
    t
}

struct Tables { stretch: [f32; 4096], squash: [f32; 1538], recip: [i32; 1024] }
/// exp(x) from +,*,/ only (bit-reproducible).
fn exp(x: f64) -> f64 {
    let y = x / 1024.0;
    let mut s = 1.0; let mut t = 1.0;
    for i in 1..12 { t = t * y / i as f64; s += t; }
    for _ in 0..10 { s *= s; }
    s
}
fn tables() -> &'static Tables {
    static T: OnceLock<Tables> = OnceLock::new();
    T.get_or_init(|| {
        let sq = |x: f64| 1.0 / (1.0 + exp(-x));
        // stretch = inverse of squash by bisection
        let stretch = std::array::from_fn(|i| {
            let p = (i as f64 + 0.5) / 4096.0;
            let (mut a, mut b) = (-12.0, 12.0);
            for _ in 0..40 { let m = (a + b) * 0.5; if sq(m) < p { a = m; } else { b = m; } }
            ((a + b) * 0.5) as f32
        });
        let squash = std::array::from_fn(|i| sq((i as f64 - 768.0) / 64.0) as f32);
        // 1 / (n + 1.6) in 1/32768, never slower than 1 / RATE_LIMIT
        let recip = std::array::from_fn(|n| ((32768 * 10) / (10 * n as i32 + 16)).max(32768 / RATE_LIMIT as i32));
        Tables { stretch, squash, recip }
    })
}

/// `bit` codes one binary event given P(1) in 1/65536; the encoder passes the event, the decoder returns it.
trait Io {
    fn bit(&mut self, b: bool, p1: u32) -> bool;
    fn raw(&mut self, v: u32, n: u32) -> u32;
}
struct EncIo { rc: rc::Enc, bw: BitWriter }
impl Io for EncIo {
    #[inline] fn bit(&mut self, b: bool, p1: u32) -> bool { self.rc.encode(b as u32, 65536 - p1); b }
    #[inline] fn raw(&mut self, v: u32, n: u32) -> u32 { self.bw.put(v, n); v }
}
struct DecIo<'a> { rc: rc::Dec<'a>, br: BitReader<'a> }
impl Io for DecIo<'_> {
    #[inline] fn bit(&mut self, _: bool, p1: u32) -> bool { self.rc.decode(65536 - p1) == 1 }
    #[inline] fn raw(&mut self, _: u32, n: u32) -> u32 { self.br.get(n) }
}

type Row = [u32; NODES];
struct Mixer { p: [Vec<Row>; NIN], w: Vec<[f32; NIN]> }
/// The tables selected by the contexts of one pixel.
struct Pixel<'a> { t: &'static Tables, r: [&'a mut Row; NIN], w: &'a mut [[f32; NIN]] }
impl Mixer {
    fn new() -> Self {
        // state = probability of 1 in the top 22 bits, visit count in the low 10
        Mixer { p: SIZES.map(|s| vec![[1 << 31; NODES]; s]), w: vec![[1.0 / NIN as f32; NIN]; NODES] }
    }
    #[inline]
    fn at(&mut self, t: &'static Tables, ctx: [usize; NIN]) -> Pixel<'_> {
        let mut c = ctx.into_iter();
        Pixel { t, r: self.p.each_mut().map(|v| &mut v[c.next().unwrap()]), w: &mut self.w }
    }
}
impl Pixel<'_> {
    #[inline]
    fn code<I: Io>(&mut self, io: &mut I, node: usize, b: bool) -> bool {
        let t = self.t;
        let w = &mut self.w[node];
        let mut x = [0f32; NIN];
        let mut s = 0f32;
        for i in 0..NIN { x[i] = t.stretch[(self.r[i][node] >> 20) as usize]; s += w[i] * x[i]; }
        let u = (s.clamp(-11.9, 11.9) + 12.0) * 64.0;
        let k = u as i32 as usize; let f = u - k as i32 as f32;
        let q = &t.squash[k..k + 2];
        let p = q[0] + (q[1] - q[0]) * f;
        let b = io.bit(b, ((p * 65536.0) as i32 as u32).clamp(24, 65536 - 24));
        let e = (if b { 1.0 - p } else { -p }) * LEARN;
        let goal = if b { 0xFFFF } else { 0 };
        for i in 0..NIN {
            w[i] += e * x[i];
            let c = &mut self.r[i][node];
            let n = *c & 1023; let q = (*c >> 10) as i32;
            let q = q + (((goal - (q >> 6)) * t.recip[n as usize]) >> 9);
            *c = (q as u32) << 10 | (n + 1).min(RATE_LIMIT - 1);
        }
        b
    }
    /// Codes x relative to base = floor(prediction).
    #[inline]
    fn value<I: Io>(&mut self, io: &mut I, base: i32, x: i32) -> i32 {
        let up = self.code(io, 0, x > base);
        let d = ((if up { x - base - 1 } else { base - x }) as u32).wrapping_add(1); // >= 1 (garbage but harmless when decoding)
        let kx = 31 - (d | 1).leading_zeros().min(31);
        let o = if up { 1 } else { 1 + SIDE };
        let mut k = 0u32;
        while k < 16 && self.code(io, o + k as usize, kx > k) { k += 1; }
        let mut v = 1u32; let mut left = k; let mut node = 1usize;
        while left > 0 && node < 4 {
            left -= 1;
            let b = self.code(io, o + 17 + (k as usize - 1) * 3 + node - 1, (d >> left) & 1 == 1);
            node = node * 2 + b as usize; v = v * 2 + b as u32;
        }
        if left > 0 { v = (v << left) | io.raw(d & ((1 << left) - 1), left); }
        let m = v as i32 - 1;
        if up { base + 1 + m } else { base - m }
    }
}
/// Quarter-octave logarithm.
#[inline] fn lg4(v: u32) -> usize { if v < 4 { v as usize } else { let e = 31 - v.leading_zeros(); (4 * (e - 1) + ((v >> (e - 2)) & 3)) as usize } }

struct Params { w: Vec<f32>, lev: [u16; NQ - 1] }

/// Codes one band. `src` is given when encoding; the band's samples are returned either way.
fn run<I: Io>(io: &mut I, w: usize, h: usize, pr: &Params, src: Option<&[u16]>) -> Vec<u16> {
    let st = w + 2 * PX;
    // Dense weights for SIMD-friendly sums: dx = -5..=6 in the five rows above, dx = -8..=-1 in the current one.
    let (mut above, mut left) = ([[0f32; LANE]; PAD], [0f32; PX]);
    for (&(dy, dx), &c) in taps().iter().zip(&pr.w) {
        if dy < 0 { above[(dy + PAD as isize) as usize][(dx + 5) as usize] = c; } else { left[(dx + PX as isize) as usize] = c; }
    }
    let bias = *pr.w.last().unwrap();
    let mut lev = vec![0u8; 65536];
    for (v, l) in lev.iter_mut().enumerate() { *l = pr.lev.partition_point(|&t| t as usize <= v) as u8; }
    let mut buf = vec![0f32; st * (h + PAD)];
    let mut out = vec![0u16; w * h];
    let mut m = Mixer::new();
    let t = tables();
    // |error| in 1/64 units for the current and the three previous rows, 3 columns of padding on each side
    let mut er: [Vec<u32>; 4] = std::array::from_fn(|_| vec![0u32; w + 6]);
    let mut col = vec![0u32; w + 6];
    for y in 0..h {
        let s = (y + PAD) * st + PX;
        if y > 0 { let v = buf[s - st]; buf[s - PX..s].fill(v); }
        for x in 0..w + 6 { col[x] = er[1][x] + er[2][x] + er[3][x]; }
        let mut wide3: u32 = col[..6].iter().sum();
        let edge = er[1][3]; er[0][..3].fill(edge);
        for x in 0..w {
            let pos = s + x;
            let mu = if y < PAD { buf[if x > 0 || y == 0 { pos - 1 } else { pos - st }] } else {
                let mut a = [0f32; 4];
                for (r, c) in above.iter().enumerate() {
                    let o = pos - (PAD - r) * st - 5;
                    let v: &[f32; LANE] = buf[o..o + LANE].try_into().unwrap();
                    for i in 0..LANE / 4 { for j in 0..4 { a[j] += v[i * 4 + j] * c[i * 4 + j]; } }
                }
                let v: &[f32; PX] = buf[pos - PX..pos].try_into().unwrap();
                for i in 0..PX / 4 { for j in 0..4 { a[j] += v[i * 4 + j] * left[i * 4 + j]; } }
                bias + ((a[0] + a[1]) + (a[2] + a[3]))
            };
            let q = (mu.clamp(0.0, 65535.0) * 64.0 + 0.5) as i32;
            let base = q >> 6; let fr = ((q >> 4) & 3) as usize;
            wide3 += col[x + 6];
            let e = &er[0][x..x + 3]; let n = &er[1][x + 2..x + 5];
            let near = 2 * (e[2] + n[1]) + e[1] + n[0] + n[2] + er[2][x + 3];
            let wide = wide3 + e[0] + e[1] + e[2];
            wide3 -= col[x];
            let l = lev[base as usize] as usize;
            let lw = lg4(wide);
            let ctx = [lg4(near).min(127) * 4 + fr, l, lw.min(127) * 4 + fr, l / 3 * 43 + (lw / 3).min(42)];
            let v = m.at(t, ctx).value(io, base, src.map_or(0, |d| d[y * w + x] as i32));
            out[y * w + x] = v as u16;
            buf[pos] = v as u16 as f32;
            let r = (v as u16 as i32) * 64 - q;
            er[0][x + 3] = r.unsigned_abs();
        }
        let v = buf[s + w - 1]; buf[s + w..s + w + PX].fill(v);
        let z = er[0][w + 2]; er[0][w + 3..].fill(z);
        er.rotate_right(1);
    }
    out
}

fn fit_band(d: &[u16], w: usize, h: usize, seed: u64) -> Params {
    let tp = taps(); let nt = tp.len();
    let mut pr = Params { w: vec![0.0; nt + 1], lev: [0; NQ - 1] };
    pr.w[nt - 1] = 1.0; // fallback: predict W
    let mut s = 0x9E37_79B9_7F4A_7C15u64 ^ (seed + 1);
    let mut next = || { s ^= s << 13; s ^= s >> 7; s ^= s << 17; s >> 8 };
    let mut tgt = Vec::with_capacity(SAMPLES);
    if h > PAD {
        // Same border rules as run(): left = first pixel of the row above, right = last pixel of the row.
        let at = |y: usize, x: isize| if x < 0 { d[(y - 1) * w] } else { d[y * w + (x as usize).min(w - 1)] } as f64;
        let n = SAMPLES.min((h - PAD) * w);
        let mut rows = Vec::with_capacity(n * nt);
        for _ in 0..n {
            let y = PAD + (next() % (h - PAD) as u64) as usize; let x = (next() % w as u64) as isize;
            for &(dy, dx) in &tp { let yy = (y as isize + dy) as usize; rows.push(if yy == 0 && x + dx < 0 { 0.0 } else { at(yy, x + dx) }); }
            tgt.push(at(y, x));
        }
        if let Some((c, _)) = fit(&rows, &tgt, nt, nt) { pr.w = c.iter().map(|&v| v as f32).collect(); }
    } else { tgt = d.iter().map(|&v| v as f64).collect(); }
    tgt.sort_unstable_by(f64::total_cmp);
    for i in 1..NQ { pr.lev[i - 1] = tgt[tgt.len() * i / NQ] as u16; }
    pr
}

/// Codes that never occur although their neighbours are common, e.g. the regular holes left by the digital
/// scaling some cameras apply to raw data. Isolated unused codes in sparse ranges are left alone, because
/// removing them would only distort the brightness scale. Values must avoid the returned codes.
fn find_holes(d: &[u16]) -> Vec<u16> {
    const R: usize = 8;
    const MIN_EXPECTED: u64 = 8;
    let mut c = vec![0u64; 65536];
    for &v in d { c[v as usize] += 1; }
    let mut cum = vec![0u64; 65537];
    for i in 0..65536 { cum[i + 1] = cum[i] + c[i]; }
    let mean = |a: usize, b: usize| (cum[b] - cum[a]) / (b - a).max(1) as u64;
    (R..65536 - R).filter(|&v| c[v] == 0 && mean(v - R, v) >= MIN_EXPECTED && mean(v + 1, v + 1 + R) >= MIN_EXPECTED).map(|v| v as u16).collect()
}
/// Order-preserving renumbering that skips the holes: (code -> index, index -> code).
fn renumber(holes: &[u16]) -> (Vec<u16>, Vec<u16>) {
    let (mut fwd, mut inv) = (vec![0u16; 65536], Vec::with_capacity(65536));
    let mut h = holes.iter().peekable();
    for v in 0..=65535u16 { if h.peek() == Some(&&v) { h.next(); } else { fwd[v as usize] = inv.len() as u16; inv.push(v); } }
    inv.resize(65536, 0); // never used by valid data
    (fwd, inv)
}

/// Serialised hole lists, and the renumbered planes (None where there is nothing to remove).
pub fn remove_holes(planes: &[&[u16]]) -> (Vec<u8>, Vec<Option<Vec<u16>>>) {
    let mut o = Vec::new();
    let holes = parallel(planes.len(), |i| find_holes(planes[i]));
    // Hole lists: distances to the previous hole as bytes (255 = continue), zlib-packed.
    let mut raw = Vec::new();
    for l in &holes {
        wr32(&mut raw, l.len() as u32);
        let mut last = 0u16;
        for &v in l { let mut d = v - last; last = v; while d >= 255 { raw.push(255); d -= 255; } raw.push(d as u8); }
    }
    put_blob(&mut o, &zl(&raw));
    let mapped: Vec<Option<Vec<u16>>> = parallel(planes.len(), |i| (!holes[i].is_empty()).then(|| { let f = renumber(&holes[i]).0; planes[i].iter().map(|&v| f[v as usize]).collect() }));
    (o, mapped)
}
/// Codes equally sized planes; the caller keeps w, h and the number of planes.
pub fn encode(planes: &[&[u16]], w: usize, h: usize) -> Vec<u8> {
    let (mut o, mapped) = remove_holes(planes);
    let planes: Vec<&[u16]> = planes.iter().zip(&mapped).map(|(p, m)| m.as_deref().unwrap_or(p)).collect();
    let bs = bands(h);
    let coded = parallel(planes.len() * bs.len(), |j| {
        let (y0, y1) = bs[j % bs.len()];
        let d = &planes[j / bs.len()][y0 * w..y1 * w];
        let pr = fit_band(d, w, y1 - y0, j as u64);
        let mut io = EncIo { rc: rc::Enc::new(), bw: BitWriter::default() };
        run(&mut io, w, y1 - y0, &pr, Some(d));
        let mut o = Vec::new();
        for c in &pr.w { o.extend_from_slice(&c.to_le_bytes()); }
        for l in pr.lev { o.extend_from_slice(&l.to_le_bytes()); }
        put_blob(&mut o, &io.rc.finish());
        o.extend_from_slice(&io.bw.finish());
        o
    });
    for c in &coded { wr32(&mut o, c.len() as u32); }
    for c in &coded { o.extend_from_slice(c); }
    o
}
pub fn read_holes(r: &mut Reader, np: usize) -> Res<Vec<Vec<u16>>> {
    let raw = unzl(r.blob()?, np.saturating_mul(4 + 65536 + 257))?;
    let mut r = Reader::new(&raw);
    (0..np).map(|_| {
        let n = r.u32()?; let mut last = 0u16;
        if n > 65536 { return Err(BAD); }
        (0..n).map(|_| loop { let d = r.u8()?; last = last.checked_add(d as u16).ok_or(BAD)?; if d < 255 { return Ok(last); } }).collect()
    }).collect()
}
pub fn restore_holes(mut v: Vec<u16>, l: &[u16]) -> Vec<u16> {
    if !l.is_empty() { let inv = renumber(l).1; for x in &mut v { *x = inv[*x as usize]; } }
    v
}
/// The geometry must have been checked with `volume`.
pub fn decode(b: &[u8], w: usize, h: usize, np: usize) -> Res<Vec<Vec<u16>>> {
    let bs = bands(h);
    let mut r = Reader::new(b);
    let holes = read_holes(&mut r, np)?;
    let lens = (0..np * bs.len()).map(|_| r.u32()).collect::<Res<Vec<_>>>()?;
    let chunks = lens.iter().map(|&l| r.take(l as usize)).collect::<Res<Vec<_>>>()?;
    let parts = parallel(chunks.len(), |j| {
        let mut r = Reader::new(chunks[j]);
        let wts = (0..taps().len() + 1).map(|_| r.f32()).collect::<Res<_>>()?;
        let mut lev = [0u16; NQ - 1];
        for l in &mut lev { *l = r.u16()?; }
        let mut io = DecIo { rc: rc::Dec::new(r.blob()?), br: BitReader::new(r.rest()) };
        let (y0, y1) = bs[j % bs.len()];
        Ok(run(&mut io, w, y1 - y0, &Params { w: wts, lev }, None))
    }).into_iter().collect::<Res<Vec<_>>>()?;
    Ok(parts.chunks(bs.len()).zip(&holes).map(|(c, l)| restore_holes(c.concat(), l)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rnd(n: usize) -> Vec<u32> { let mut s = 0x1234_5678_9ABC_DEFu64; (0..n).map(|_| { s ^= s << 13; s ^= s >> 7; s ^= s << 17; (s >> 16) as u32 }).collect() }
    fn rt(d: Vec<u16>, w: usize, h: usize) -> usize { let c = encode(&[&d[..], &d[..]], w, h); assert!(decode(&c, w, h, 2).unwrap() == [d.clone(), d], "{w}x{h}"); c.len() }
    #[test] fn extreme_values_and_shapes() {
        for (w, h) in [(1, 1), (1, 40), (40, 1), (2, 7), (7, 6), (3, 800), (61, 47)] {
            let r = rnd(w * h);
            rt(r.iter().map(|&x| x as u16).collect(), w, h);
            rt(r.iter().map(|&x| if x & 1 == 0 { 0 } else { 65535 }).collect(), w, h);
            rt(r.iter().map(|&x| if x % 50 == 0 { 65535 } else { 3 }).collect(), w, h);
            rt(vec![65535; w * h], w, h); rt(vec![0; w * h], w, h);
        }
    }
    #[test] fn regular_holes_cost_nothing() {
        let (w, h) = (700, 500);
        let r = rnd(w * h);
        let dense: Vec<u16> = r.iter().map(|x| 1000 + (x % 64) as u16).collect();
        let mut comb: Vec<u16> = dense.iter().map(|&v| v / 4 * 5 + v % 4).collect(); // every 5th code unused
        let (a, b) = (rt(dense, w, h), rt(comb.clone(), w, h));
        assert!(b < a + a / 200, "{a} {b}");
        comb[0] = 65535; comb[1] = 0; comb[2] = 1254; // outliers, one of them inside a hole
        rt(comb, w, h);
    }
    #[test] fn noise_is_close_to_its_entropy() {
        // uniform over 64 values: exactly 6 bits
        let (w, h) = (700, 500); let n = rt(rnd(w * h).iter().map(|x| 1000 + (x % 64) as u16).collect(), w, h);
        let bpp = n as f64 * 8.0 / (2 * w * h) as f64;
        assert!((6.0..6.12).contains(&bpp), "{bpp}");
    }
    /// The tables are part of the format: any change here breaks old files.
    #[test] fn tables_are_frozen() {
        let t = tables();
        let mut b = Vec::new();
        for v in t.stretch.iter().chain(&t.squash) { b.extend_from_slice(&v.to_bits().to_le_bytes()); }
        for v in &t.recip { b.extend_from_slice(&v.to_le_bytes()); }
        assert_eq!(crate::sha256(&b)[..8], [0x8a, 0x85, 0xca, 0x01, 0x94, 0x7a, 0xcf, 0x61]);
    }
}
