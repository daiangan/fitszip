//! Lossless coding of float32 images (BITPIX = -32, one or more planes).
//!
//! Each plane is cut into independent row bands (parallelism, locally fitted weights). A pixel is predicted
//! in f64 from causal neighbours and, when it helps, from already coded planes. The residual is taken between
//! integers: `Map` is a monotone float -> integer bijection whose step is max(ulp, 2^-e), so files whose values
//! are multiples of 2^-e do not pay for mantissa bits that are always zero.
//! Prediction uses only f64 +,* in a fixed order, so it is reproducible on any IEEE-754 platform.
use crate::{fast::solve, io::{put_blob, put_varint, unzl, zl, Reader, Res, BAD}, rc::{self, Bit}};
use std::sync::{atomic::{AtomicUsize, Ordering}, Mutex};

const BAND: usize = 512;
const PAD: usize = 3;
const SAMPLES: usize = 30_000;
const NLEV: usize = 8;
const NLG: usize = 144;
const NCLS: usize = 64;

/// Causal neighbours in the same plane.
const SAME: [(isize, isize); 24] = [
    (-3,-3),(-3,-2),(-3,-1),(-3,0),(-3,1),(-3,2),(-3,3),
    (-2,-3),(-2,-2),(-2,-1),(-2,0),(-2,1),(-2,2),(-2,3),
    (-1,-3),(-1,-2),(-1,-1),(-1,0),(-1,1),(-1,2),(-1,3),
    (0,-3),(0,-2),(0,-1)];
/// Neighbours in each previously coded plane.
const CROSS: [(isize, isize); 9] = [(-1,-1),(-1,0),(-1,1),(0,-1),(0,0),(0,1),(1,-1),(1,0),(1,1)];

fn pow2(e: i32) -> f64 { f64::from_bits(((1023 + e) as u64) << 52) }

#[derive(Clone, Copy)]
struct Map { e: u32, thr: u32, up: f64, down: f64 }
impl Map {
    /// e = 149 is the plain ordered-integer view of the float bits.
    fn new(e: u32) -> Self { Map { e, thr: (151 - e) << 23, up: pow2(e as i32), down: pow2(-(e as i32)) } }
    #[inline] fn fwd(&self, x: f32) -> i64 {
        let m = x.to_bits() & 0x7FFF_FFFF;
        let v = if m < self.thr { (f32::from_bits(m) as f64 * self.up + 0.5) as i64 } else { (m - self.thr) as i64 + (1 << 24) };
        if x.is_sign_negative() { -v } else { v }
    }
    #[inline] fn inv(&self, v: i64) -> f32 {
        let a = v.unsigned_abs();
        let m = if a < 1 << 24 { ((a as f64 * self.down) as f32).to_bits() } else { ((a - (1 << 24)) as u32).wrapping_add(self.thr) };
        f32::from_bits(m | if v < 0 { 0x8000_0000 } else { 0 })
    }
}
/// Fractional bits needed to write x exactly.
pub(crate) fn frac_bits(x: f32) -> u32 {
    let b = x.to_bits() & 0x7FFF_FFFF;
    if b == 0 || b >= 0x7F80_0000 { return 0; }
    let ex = (b >> 23) as i32;
    let m = (b & 0x7F_FFFF) | if ex > 0 { 0x80_0000 } else { 0 };
    (150 - ex.max(1) - m.trailing_zeros() as i32).max(0) as u32
}

#[derive(Default)]
pub(crate) struct BitWriter { out: Vec<u8>, acc: u64, n: u32 }
impl BitWriter {
    #[inline] pub(crate) fn put(&mut self, v: u32, bits: u32) {
        self.acc |= (v as u64) << self.n; self.n += bits;
        while self.n >= 8 { self.out.push(self.acc as u8); self.acc >>= 8; self.n -= 8; }
    }
    pub(crate) fn finish(mut self) -> Vec<u8> { if self.n > 0 { self.out.push(self.acc as u8); } self.out }
}
pub(crate) struct BitReader<'a> { b: &'a [u8], p: usize, acc: u64, n: u32 }
impl<'a> BitReader<'a> {
    pub(crate) fn new(b: &'a [u8]) -> Self { BitReader { b, p: 0, acc: 0, n: 0 } }
    #[inline] pub(crate) fn get(&mut self, bits: u32) -> u32 {
        while self.n < bits { self.acc |= (*self.b.get(self.p).unwrap_or(&0) as u64) << self.n; self.p += 1; self.n += 8; }
        let v = (self.acc & ((1u64 << bits) - 1)) as u32; self.acc >>= bits; self.n -= bits; v
    }
}
/// One code path for both directions, so encoder and decoder cannot drift apart.
trait Io {
    fn bit(&mut self, b: u32, m: &mut Bit) -> u32;
    fn raw(&mut self, v: u32, bits: u32) -> u32;
}
struct EncIo { rc: rc::Enc, bw: BitWriter }
impl Io for EncIo {
    #[inline] fn bit(&mut self, b: u32, m: &mut Bit) -> u32 { self.rc.encode(b, m.p0()); m.upd_slow(b); b }
    #[inline] fn raw(&mut self, v: u32, bits: u32) -> u32 { self.bw.put(v, bits); v }
}
struct DecIo<'a> { rc: rc::Dec<'a>, br: BitReader<'a> }
impl Io for DecIo<'_> {
    #[inline] fn bit(&mut self, _: u32, m: &mut Bit) -> u32 { let b = self.rc.decode(m.p0()); m.upd_slow(b); b }
    #[inline] fn raw(&mut self, _: u32, bits: u32) -> u32 { self.br.get(bits) }
}

struct Model { cls: Vec<Bit>, mant: Vec<Bit>, sign: [Bit; 9] }
impl Model {
    fn new() -> Self {
        Model { cls: vec![Bit::new(); NLG * NLEV * NCLS], mant: vec![Bit::new(); NLG * NCLS * 4], sign: [Bit::new(); 9] }
    }
}
#[inline]
fn code_residual<I: Io>(io: &mut I, m: &mut Model, lg: usize, lev: usize, sc: usize, r: i64) -> i64 {
    let ar = r.unsigned_abs();
    let kenc = 64 - ar.leading_zeros();
    let t = &mut m.cls[(lg * NLEV + lev) * NCLS..][..NCLS];
    let mut node = 1usize;
    for i in (0..6).rev() { node = node * 2 + io.bit((kenc >> i) & 1, &mut t[node]) as usize; }
    let k = (node - NCLS) as u32;
    if k == 0 { return 0; }
    let mut left = k - 1;
    let mut mag = 1u64;
    let mt = &mut m.mant[(lg * NCLS + k as usize) * 4..][..4];
    let mut node = 1usize;
    while left > 0 && node < 4 {
        left -= 1;
        let b = io.bit((ar >> left) as u32 & 1, &mut mt[node]);
        node = node * 2 + b as usize; mag = mag * 2 + b as u64;
    }
    while left > 0 {
        let n = left.min(24); left -= n;
        mag = (mag << n) | io.raw((ar >> left) as u32 & ((1u32 << n) - 1), n) as u64;
    }
    if io.bit((r < 0) as u32, &mut m.sign[sc]) == 1 { -(mag as i64) } else { mag as i64 }
}
/// Quarter-octave logarithm.
#[inline] fn lg4(v: u64) -> usize { if v < 4 { return v as usize; } let e = 63 - v.leading_zeros(); (4 * (e as usize - 1) + ((v >> (e - 2)) & 3) as usize).min(NLG - 1) }

#[inline]
pub fn dot(d: &[f32], pos: usize, taps: &[(isize, f64)]) -> f64 {
    let mut s = [0f64; 4];
    let ch = taps.chunks_exact(4);
    let rem = ch.remainder();
    let at = |o: isize| d[(pos as isize + o) as usize] as f64;
    for c in ch { for j in 0..4 { s[j] += at(c[j].0) * c[j].1; } }
    let mut t = (s[0] + s[1]) + (s[2] + s[3]);
    for &(o, w) in rem { t += at(o) * w; }
    t
}

/// Fits weights towards L1 (IRLS) on centred data. Returns (weights.., bias) and mean log2 |residual|.
pub fn fit(rows: &[f64], tgt: &[f64], stride: usize, cols: usize) -> Option<(Vec<f64>, f64)> {
    let n = tgt.len();
    let row = |i: usize| &rows[i * stride..i * stride + cols];
    let mut mean = vec![0f64; cols + 1];
    for i in 0..n { for (m, v) in mean.iter_mut().zip(row(i)) { *m += v; } mean[cols] += tgt[i]; }
    for m in &mut mean { *m /= n as f64; }
    let nt = cols + 1;
    let mut wt = vec![1f64; n];
    let mut res = vec![0f64; n];
    let mut best = None;
    let mut c = vec![0f64; nt];
    for _ in 0..6 {
        let mut a = vec![vec![0f64; nt]; nt];
        let mut b = vec![0f64; nt];
        for i in 0..n {
            for ((c, v), m) in c.iter_mut().zip(row(i)).zip(&mean) { *c = v - m; }
            c[cols] = 1.0;
            let t = tgt[i] - mean[cols];
            for p in 0..nt {
                let q = wt[i] * c[p];
                b[p] += q * t;
                for (x, y) in a[p][..=p].iter_mut().zip(&c) { *x += q * y; }
            }
        }
        for p in 0..nt { for q in p + 1..nt { a[p][q] = a[q][p]; } }
        let tr = (0..cols).map(|p| a[p][p]).sum::<f64>() / cols as f64;
        if !(tr > 0.0) || !tr.is_finite() { break; }
        for p in 0..cols { a[p][p] += 1e-9 * tr; }
        // scale so that the pivot test in solve() is meaningful for any data range
        let s = 1.0 / tr;
        for p in 0..nt { for v in &mut a[p] { *v *= s; } b[p] *= s; }
        let Some(sol) = solve(a, b) else { break };
        for i in 0..n {
            let mut p = sol[cols] + mean[cols];
            for ((w, v), m) in sol.iter().zip(row(i)).zip(&mean) { p += w * (v - m); }
            res[i] = (tgt[i] - p).abs();
        }
        let mut srt = res.clone(); srt.sort_unstable_by(f64::total_cmp);
        let floor = 0.05 * srt[n / 2] + 1e-300;
        for i in 0..n { wt[i] = 1.0 / res[i].max(floor); }
        let top = srt[n / 2].max(1e-300);
        for w in &mut wt { *w *= top; }
        let score = res.iter().map(|r| (r + 1e-3 * top).log2()).sum::<f64>() / n as f64;
        let mut w = sol[..cols].to_vec();
        w.push(sol[cols] + mean[cols] - sol.iter().zip(&mean).take(cols).map(|(w, m)| w * m).sum::<f64>());
        if w.iter().any(|v| !v.is_finite()) { break; }
        best = Some((w, score));
    }
    best
}

pub struct Geo { pub w: usize, pub h: usize, pub st: usize }
impl Geo {
    pub fn new(w: usize, h: usize) -> Self { Geo { w, h, st: w + 2 * PAD } }
    #[inline] fn at(&self, y: usize, x: usize) -> usize { (y + PAD) * self.st + x + PAD }
    fn alloc(&self) -> Vec<f32> { vec![0f32; self.st * (self.h + PAD + 1)] }
}
#[inline] pub fn clean(x: f32) -> f32 { if x.is_finite() { x } else { 0.0 } }

/// Replicates borders of a finished plane so that it can serve as a cross-plane reference.
pub fn pad_done(b: &mut [f32], g: &Geo) {
    for y in 0..g.h { let (l, r) = (g.at(y, 0), g.at(y, g.w - 1)); let (a, z) = (b[l], b[r]); b[l - PAD..l].fill(a); b[r + 1..r + 1 + PAD].fill(z); }
    let (top, bot) = (g.at(0, 0) - PAD, g.at(g.h - 1, 0) - PAD);
    b.copy_within(top..top + g.st, top - g.st);
    b.copy_within(bot..bot + g.st, bot + g.st);
}

struct Params { ncross: usize, w: Vec<f64>, lev: [f32; NLEV - 1] }

/// Codes one plane of one band. `src` holds the pixels when encoding; in both directions `buf` ends up
/// with the cleaned pixels and `out` (decoder) with the exact values.
fn run_plane<I: Io>(io: &mut I, mask: Option<&[u8]>, g: &Geo, map: &Map, pr: &Params, prev: &[Vec<f32>], src: Option<&[f32]>, buf: &mut [f32], out: &mut Vec<f32>) {
    let off = |&(dy, dx): &(isize, isize)| dy * g.st as isize + dx;
    let taps: Vec<(isize, f64)> = SAME.iter().map(off).zip(pr.w.iter().copied()).collect();
    let cross: Vec<Vec<(isize, f64)>> = (0..pr.ncross).map(|c| CROSS.iter().map(off).zip(pr.w[24 + 9 * c..].iter().copied()).collect()).collect();
    let bias = *pr.w.last().unwrap();
    let mut m = Model::new();
    let fmax = f32::MAX as f64;
    // |residual| history with one column of padding left and two right
    let rs = g.w + 4;
    let (mut r1, mut r2, mut r0) = (vec![0u32; rs], vec![0u32; rs], vec![0u32; rs]);
    for y in 0..g.h {
        let s = g.at(y, 0);
        if y > 0 { let v = buf[s - g.st]; buf[s - PAD..s].fill(v); }
        r0[0] = r1[2]; r0[1] = r1[2];
        for x in 0..g.w {
            let pos = s + x;
            if mask.is_some_and(|m| m[y * g.w + x] != 0) {
                buf[pos] = hole_fill(mask.unwrap(), buf, g, y, x);
                r0[x + 2] = ((r0[x + 1] as u64 + r1[x + 2] as u64) / 2) as u32;
                if src.is_none() { out.push(0.0); }
                continue;
            }
            let p = if y < PAD { buf[if x > 0 || y == 0 { pos - 1 } else { pos - g.st }] } else {
                let mut t = bias + dot(buf, pos, &taps);
                for (c, ct) in cross.iter().enumerate() { t += dot(&prev[c], pos, ct); }
                t.clamp(-fmax, fmax) as f32
            };
            let pi = map.fwd(p);
            let e = 2 * (r0[x + 1] as u64 + r1[x + 2] as u64) + r0[x] as u64 + r1[x + 1] as u64 + r1[x + 3] as u64 + r2[x + 2] as u64;
            let lev = pr.lev.iter().filter(|&&t| p >= t).count();
            let sg = |v: f32| (v > p) as usize + (v >= p) as usize;
            let sc = sg(buf[pos - 1]) * 3 + sg(buf[pos - g.st]);
            let r = src.map_or(0, |d| map.fwd(d[y * g.w + x]) - pi);
            let r = code_residual(io, &mut m, lg4(e), lev, sc, r);
            r0[x + 2] = r.unsigned_abs().min(u32::MAX as u64) as u32;
            let v = match src { Some(d) => d[y * g.w + x], None => { let v = map.inv(pi.wrapping_add(r)); out.push(v); v } };
            buf[pos] = clean(v);
        }
        let v = buf[s + g.w - 1]; buf[s + g.w..s + g.w + PAD].fill(v);
        r0[g.w + 2] = r0[g.w + 1]; r0[g.w + 3] = r0[g.w + 1];
        std::mem::swap(&mut r1, &mut r2); std::mem::swap(&mut r0, &mut r1);
    }
}

/// Stand-in for a masked pixel: the pixel above, or the left one inside a hole.
#[inline] fn hole_fill(m: &[u8], buf: &[f32], g: &Geo, y: usize, x: usize) -> f32 {
    let pos = g.at(y, x);
    if y > 0 && (x == 0 || m[(y - 1) * g.w + x] == 0) { buf[pos - g.st] } else if x > 0 { buf[pos - 1] } else { 0.0 }
}
fn fit_plane(mask: Option<&[u8]>, g: &Geo, cur: &[f32], prev: &[Vec<f32>], seed: u64) -> Params {
    let mut pr = Params { ncross: 0, w: vec![0.0; 25], lev: [0.0; NLEV - 1] };
    pr.w[23] = 1.0; // fallback: predict W
    if g.h <= PAD + 1 { return pr; }
    let n = SAMPLES.min((g.h - PAD) * g.w);
    let ncols = 24 + 9 * prev.len();
    let (mut rows, mut tgt) = (Vec::with_capacity(n * ncols), Vec::with_capacity(n));
    let mut s = 0x9E37_79B9_7F4A_7C15u64 ^ (seed + 1);
    let mut next = || { s ^= s << 13; s ^= s >> 7; s ^= s << 17; s >> 8 };
    for _ in 0..n {
        let y = PAD + (next() % (g.h - PAD) as u64) as usize;
        let x = (next() % g.w as u64) as usize;
        if mask.is_some_and(|m| m[y * g.w + x] != 0) { continue; }
        let pos = g.at(y, x);
        let mut push = |b: &[f32], o: &[(isize, isize)]| for &(dy, dx) in o { rows.push(b[(pos as isize + dy * g.st as isize + dx) as usize] as f64); };
        push(cur, &SAME);
        for p in prev { push(p, &CROSS); }
        tgt.push(cur[pos] as f64);
    }
    if tgt.len() < 200.min(n) { return pr; }
    let mut score = f64::INFINITY;
    if let Some((w, sc)) = fit(&rows, &tgt, ncols, 24) { pr.w = w; score = sc; }
    if !prev.is_empty() {
        if let Some((w, sc)) = fit(&rows, &tgt, ncols, ncols) { if sc < score - 0.02 { pr.w = w; pr.ncross = prev.len(); } }
    }
    let mut t: Vec<f32> = tgt.iter().map(|&v| v as f32).collect(); t.sort_unstable_by(f32::total_cmp);
    for i in 1..NLEV { pr.lev[i - 1] = t[t.len() * i / NLEV]; }
    pr
}

fn encode_band(px: &[Vec<f32>], masks: Option<&[&[u8]]>, g: &Geo, map: &Map, seed: u64) -> Vec<u8> {
    let mut o = Vec::new();
    let mut prev: Vec<Vec<f32>> = Vec::new();
    for (c, src) in px.iter().enumerate() {
        let mut full = g.alloc();
        let mask = masks.map(|m| m[c]);
        for y in 0..g.h { for x in 0..g.w { full[g.at(y, x)] = match mask { Some(m) if m[y * g.w + x] != 0 => hole_fill(m, &full, g, y, x), _ => clean(src[y * g.w + x]) }; } }
        pad_done(&mut full, g);
        let pr = fit_plane(mask, g, &full, &prev, seed * 8 + c as u64);
        let mut io = EncIo { rc: rc::Enc::new(), bw: BitWriter::default() };
        let mut buf = g.alloc();
        run_plane(&mut io, mask, g, map, &pr, &prev, Some(src), &mut buf, &mut Vec::new());
        o.push(pr.ncross as u8);
        for w in &pr.w { o.extend_from_slice(&w.to_le_bytes()); }
        for l in pr.lev { o.extend_from_slice(&l.to_le_bytes()); }
        put_blob(&mut o, &io.rc.finish()); put_blob(&mut o, &io.bw.finish());
        // Two reference planes are enough for RGB and bound the cost for cubes.
        prev.push(full); if prev.len() > 2 { prev.remove(0); }
    }
    o
}
fn decode_band(b: &[u8], np: usize, masks: Option<&[&[u8]]>, g: &Geo, map: &Map) -> Res<Vec<Vec<f32>>> {
    let (mut r, mut res) = (Reader::new(b), Vec::new());
    let mut prev: Vec<Vec<f32>> = Vec::new();
    for c in 0..np {
        let ncross = r.u8()? as usize;
        if ncross > prev.len() { return Err(BAD); }
        let w = (0..25 + 9 * ncross).map(|_| r.f64()).collect::<Res<_>>()?;
        let mut lev = [0f32; NLEV - 1];
        for l in &mut lev { *l = r.f32()?; }
        let mut io = DecIo { rc: rc::Dec::new(r.blob()?), br: BitReader::new(r.blob()?) };
        let mut buf = g.alloc();
        let mut out = Vec::with_capacity(g.w * g.h);
        run_plane(&mut io, masks.map(|m| m[c]), g, map, &Params { ncross, w, lev }, &prev, None, &mut buf, &mut out);
        pad_done(&mut buf, g);
        prev.push(buf); if prev.len() > 2 { prev.remove(0); }
        res.push(out);
    }
    Ok(res)
}

pub fn parallel<T: Send>(n: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let done = Mutex::new((0..n).map(|_| None).collect::<Vec<Option<T>>>());
    let nt = std::thread::available_parallelism().map_or(4, |v| v.get()).min(n);
    std::thread::scope(|s| for _ in 0..nt {
        s.spawn(|| loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            if i >= n { break; }
            let r = f(i);
            done.lock().unwrap()[i] = Some(r);
        });
    });
    done.into_inner().unwrap().into_iter().map(|v| v.unwrap()).collect()
}
pub fn bands(h: usize) -> Vec<(usize, usize)> {
    let n = ((h + BAND / 2) / BAND).max(1);
    (0..n).map(|i| (h * i / n, h * (i + 1) / n)).collect()
}
fn be(c: &[u8]) -> f32 { f32::from_be_bytes([c[0], c[1], c[2], c[3]]) }

fn band_masks<'a>(m: Option<&'a [u8]>, w: usize, h: usize, np: usize, (y0, y1): (usize, usize)) -> Option<Vec<&'a [u8]>> {
    m.map(|m| (0..np).map(|c| &m[(c * h + y0) * w..(c * h + y1) * w]).collect())
}
/// `px` is the big-endian FITS data unit of `np` planes of w x h pixels.
/// Pixels with a non-zero `mask` byte are not coded at all: the decoder needs the same mask and returns 0 for them.
pub fn encode(px: &[u8], w: usize, h: usize, np: usize, mask: Option<&[u8]>) -> Vec<u8> {
    let hidden = |i: usize| mask.is_some_and(|m| m[i] != 0);
    let map = Map::new(px.chunks_exact(4).enumerate().filter(|&(i, _)| !hidden(i)).map(|(_, c)| frac_bits(be(c))).max().unwrap_or(0).min(149));
    // Non-finite pixels and -0.0 go to a side list (varint position delta, raw bits) and are replaced
    // by the previous regular value, which costs the main stream almost nothing.
    let (mut exc, mut last, mut fill) = (Vec::new(), 0usize, 0f32);
    let mut vals: Vec<f32> = Vec::with_capacity(px.len() / 4);
    for (i, c) in px.chunks_exact(4).enumerate() {
        let x = be(c);
        if hidden(i) {} else if x.is_finite() && x.to_bits() != 0x8000_0000 { fill = x; } else {
            put_varint(&mut exc, i - last); last = i; exc.extend_from_slice(c);
        }
        vals.push(fill);
    }
    let bs = bands(h);
    let coded = parallel(bs.len(), |i| {
        let (y0, y1) = bs[i];
        let planes: Vec<Vec<f32>> = (0..np).map(|c| vals[(c * h + y0) * w..(c * h + y1) * w].to_vec()).collect();
        encode_band(&planes, band_masks(mask, w, h, np, bs[i]).as_deref(), &Geo::new(w, y1 - y0), &map, i as u64)
    });
    let mut o = Vec::new();
    o.push(map.e as u8);
    put_blob(&mut o, &zl(&exc));
    for c in &coded { o.extend_from_slice(&(c.len() as u64).to_le_bytes()); }
    for c in &coded { o.extend_from_slice(c); }
    o
}
/// The geometry must have been checked with `volume`, and the mask must have one byte per sample.
pub fn decode(b: &[u8], w: usize, h: usize, np: usize, mask: Option<&[u8]>) -> Res<Vec<u8>> {
    let mut r = Reader::new(b);
    let e = r.u8()? as u32;
    if e > 149 { return Err(BAD); }
    let map = Map::new(e);
    let exc = unzl(r.blob()?, (w * h * np).saturating_mul(14))?;
    let bs = bands(h);
    let lens = bs.iter().map(|_| usize::try_from(r.u64()?).map_err(|_| BAD)).collect::<Res<Vec<_>>>()?;
    let chunks = lens.iter().map(|&l| r.take(l)).collect::<Res<Vec<_>>>()?;
    let mut out = vec![0u8; w * h * np * 4];
    // Slices of the output, one per (band, plane), so that each band is written by its own thread.
    let mut parts: Vec<Vec<&mut [u8]>> = bs.iter().map(|_| Vec::new()).collect();
    let mut rest = &mut out[..];
    for _ in 0..np { for (i, &(y0, y1)) in bs.iter().enumerate() { let (a, r) = rest.split_at_mut((y1 - y0) * w * 4); parts[i].push(a); rest = r; } }
    let parts: Vec<Mutex<Vec<&mut [u8]>>> = parts.into_iter().map(Mutex::new).collect();
    parallel(bs.len(), |i| {
        let res = decode_band(chunks[i], np, band_masks(mask, w, h, np, bs[i]).as_deref(), &Geo::new(w, bs[i].1 - bs[i].0), &map)?;
        for (dst, src) in parts[i].lock().unwrap().iter_mut().zip(&res) {
            for (d, v) in dst.chunks_exact_mut(4).zip(src) { d.copy_from_slice(&v.to_be_bytes()); }
        }
        Ok(())
    }).into_iter().collect::<Res<()>>()?;
    drop(parts);
    let (mut r, mut i) = (Reader::new(&exc), 0usize);
    while !r.is_empty() {
        i = i.checked_add(r.varint()?).filter(|&i| i < w * h * np).ok_or(BAD)?;
        out[i * 4..i * 4 + 4].copy_from_slice(r.take(4)?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rt(v: &[f32], w: usize, h: usize, np: usize) -> usize {
        let px: Vec<u8> = v.iter().flat_map(|x| x.to_be_bytes()).collect();
        let c = encode(&px, w, h, np, None);
        assert!(decode(&c, w, h, np, None).unwrap() == px, "{w}x{h}x{np}");
        c.len()
    }
    fn rnd(n: usize) -> Vec<u32> { let mut s = 0x1234_5678_9ABC_DEFu64; (0..n).map(|_| { s ^= s << 13; s ^= s >> 7; s ^= s << 17; (s >> 16) as u32 }).collect() }
    #[test] fn map_is_bijective() {
        for e in [0u32, 5, 24, 28, 60, 149] {
            let m = Map::new(e);
            for b in rnd(200_000).into_iter().chain([0, 1, 0x7F80_0000, 0x7F7F_FFFF, 0xFFC0_0001, 0x3F80_0000]) {
                let x = f32::from_bits(b);
                if frac_bits(x) <= e && b != 0x8000_0000 { assert_eq!(m.inv(m.fwd(x)).to_bits(), b, "e={e} b={b:08x}"); }
            }
        }
    }
    #[test] fn arbitrary_bit_patterns() {
        let (w, h) = (61, 47);
        let v: Vec<f32> = rnd(w * h * 3).into_iter().map(f32::from_bits).collect();
        rt(&v, w, h, 3); rt(&v[..w * h], w, h, 1);
    }
    #[test] fn special_values() {
        let (w, h) = (90, 1100);
        let mut v: Vec<f32> = rnd(w * h * 3).iter().map(|r| 0.1 + (r % 1000) as f32 * 1e-6).collect();
        for (i, x) in v.iter_mut().enumerate() { match i % 97 { 0 => *x = f32::NAN, 1 => *x = -0.0, 2 => *x = f32::INFINITY, 3 => *x = 0.0, 4 => *x = -1e-42, 5 => *x = f32::MIN, _ => {} } }
        rt(&v, w, h, 3);
        for x in v.iter_mut().take(w * 600) { *x = f32::NAN; }
        rt(&v, w, h, 3);
        assert!(rt(&vec![0.25; w * h], w, h, 1) < 4000);
        assert!(rt(&vec![f32::NAN; w * h], w, h, 1) < 4000);
    }
    #[test] fn tiny_shapes() { for (w, h) in [(1, 1), (1, 9), (9, 1), (2, 5), (5, 4), (3, 700)] { let v: Vec<f32> = rnd(w * h * 2).iter().map(|r| *r as f32 / 7e9).collect(); rt(&v, w, h, 2); } }
    #[test] fn fixed_point_values_are_cheaper() {
        let (w, h) = (256, 256);
        let r = rnd(w * h);
        let fine: Vec<f32> = r.iter().map(|r| 0.01 + (r % 65536) as f32 * 1e-8).collect();
        let grid: Vec<f32> = fine.iter().map(|x| (x * 16777216.0).round() / 16777216.0).collect();
        assert!(rt(&grid, w, h, 1) + w * h / 4 < rt(&fine, w, h, 1));
    }
}
