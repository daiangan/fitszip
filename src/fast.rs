//! Fast coder for 16-bit samples: an L1-fitted 12-tap linear predictor in integer arithmetic; the residual is coded with one
//! adaptive model per bit, selected by predicted level x local error energy.
use crate::{io::{wr32, Reader, Res, BAD}, rc::{self, Bit}};

trait Coder {
    fn code(&mut self, bit: u32, m: &mut Bit) -> u32;
    fn raw(&mut self, bit: u32) -> u32;
}
impl Coder for rc::Enc {
    #[inline] fn code(&mut self, bit: u32, m: &mut Bit) -> u32 { self.encode(bit, m.p0()); m.upd(bit); bit }
    #[inline] fn raw(&mut self, bit: u32) -> u32 { self.encode(bit, 32768); bit }
}
impl<'a> Coder for rc::Dec<'a> {
    #[inline] fn code(&mut self, _bit: u32, m: &mut Bit) -> u32 { let b = self.decode(m.p0()); m.upd(b); b }
    #[inline] fn raw(&mut self, _bit: u32) -> u32 { self.decode(32768) }
}

const OFFS: [(i32, i32); 12] = [(0,-1),(0,-2),(0,-3),(-1,-2),(-1,-1),(-1,0),(-1,1),(-1,2),(-2,-1),(-2,0),(-2,1),(-3,0)];
const NT: usize = 13;
const NLEV: usize = 16;
const NE: usize = 8;
const MAXK: usize = 17;

struct Model { unary: Vec<Bit>, mant: Vec<Bit>, sign: Vec<Bit> }
impl Model {
    fn new() -> Self {
        let nctx = NLEV * NE;
        Model { unary: vec![Bit::new(); nctx * MAXK], mant: vec![Bit::new(); nctx * MAXK * 3], sign: vec![Bit::new(); 9 * 4] }
    }
}
#[inline]
fn code_residual<C: Coder>(c: &mut C, m: &mut Model, ctx: usize, sc: usize, r: i32) -> i32 {
    let ar = r.unsigned_abs();
    let kenc = (32 - ar.leading_zeros()) as usize;
    let mut k = 0usize;
    while k < 16 {
        let b = c.code((kenc > k) as u32, &mut m.unary[ctx * MAXK + k]);
        if b == 0 { break; }
        k += 1;
    }
    if k == 0 { return 0; }
    let mut mag: u32 = 1;
    let nb = k - 1;
    let mut node = 0usize;
    for i in 0..nb {
        let bp = nb - 1 - i;
        let be = (ar >> bp) & 1;
        let b = if i < 2 {
            let b = c.code(be, &mut m.mant[(ctx * MAXK + k) * 3 + node]);
            if i == 0 { node = 1 + b as usize; }
            b
        } else { c.raw(be) };
        mag = (mag << 1) | b;
    }
    let s = c.code((r < 0) as u32, &mut m.sign[sc * 4 + k.min(4) - 1]);
    if s == 1 { -(mag as i32) } else { mag as i32 }
}

#[inline]
fn fetch(d: &[u16], w: usize, y: usize, x: usize, dy: i32, dx: i32) -> i64 {
    let yy = (y as i32 + dy).max(0) as usize;
    let xx = (x as i32 + dx).clamp(0, w as i32 - 1) as usize;
    if yy == y && xx >= x { return if x > 0 { d[y * w + x - 1] as i64 } else { 0 }; }
    d[yy * w + xx] as i64
}
#[inline]
fn predict(d: &[u16], w: usize, y: usize, x: usize, wts: &[i32; NT], vmax: i64) -> i32 {
    let mut acc: i64 = wts[12] as i64;
    if y >= 3 && x >= 3 && x + 3 <= w {
        let base = y * w + x;
        for (i, &(dy, dx)) in OFFS.iter().enumerate() {
            let idx = (base as isize + dy as isize * w as isize + dx as isize) as usize;
            acc += wts[i] as i64 * d[idx] as i64;
        }
    } else {
        for (i, &(dy, dx)) in OFFS.iter().enumerate() { acc += wts[i] as i64 * fetch(d, w, y, x, dy, dx); }
    }
    (((acc + 32768) >> 16).clamp(0, vmax)) as i32
}
#[inline]
fn energy(ar: &[u16], w: usize, y: usize, x: usize) -> u32 {
    let mut e = 0u32;
    if x > 0 { e += ar[y * w + x - 1] as u32; }
    if y > 0 {
        e += ar[(y - 1) * w + x] as u32;
        if x > 0 { e += ar[(y - 1) * w + x - 1] as u32; }
        if x + 1 < w { e += ar[(y - 1) * w + x + 1] as u32; }
    }
    e
}
#[inline] fn bucket(th: &[u32], v: u32) -> usize { th.iter().filter(|&&t| v >= t).count() }
#[inline]
fn signctx(d: &[u16], w: usize, y: usize, x: usize, pred: i32) -> usize {
    let s = |v: i64| -> usize { if v < pred as i64 { 0 } else if v == pred as i64 { 1 } else { 2 } };
    let wv = if x > 0 { s(d[y * w + x - 1] as i64) } else { 1 };
    let nv = if y > 0 { s(d[(y - 1) * w + x] as i64) } else { 1 };
    wv * 3 + nv
}

pub fn solve(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for col in 0..n {
        let mut piv = col;
        for r in col + 1..n { if a[r][col].abs() > a[piv][col].abs() { piv = r; } }
        if a[piv][col].abs() < 1e-12 { return None; }
        a.swap(col, piv); b.swap(col, piv);
        for r in col + 1..n {
            let f = a[r][col] / a[col][col];
            for c2 in col..n { let v = a[col][c2]; a[r][c2] -= f * v; }
            let bv = b[col]; b[r] -= f * bv;
        }
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let mut s = b[i];
        for j in i + 1..n { s -= a[i][j] * x[j]; }
        x[i] = s / a[i][i];
    }
    Some(x)
}
fn fit_weights(d: &[u16], w: usize, h: usize) -> [i32; NT] {
    let mut out = [0i32; NT];
    out[0] = 65536; // fallback: predict W
    if w < 12 || h < 8 { return out; }
    let nsamp = 200_000usize.min((w - 6) * (h - 3));
    let mut rows: Vec<[f64; NT]> = Vec::with_capacity(nsamp);
    let mut tgt: Vec<f64> = Vec::with_capacity(nsamp);
    let mut s: u64 = 0x9E3779B97F4A7C15;
    for _ in 0..nsamp {
        s ^= s << 13; s ^= s >> 7; s ^= s << 17;
        let y = 3 + (s % (h as u64 - 3)) as usize;
        s ^= s << 13; s ^= s >> 7; s ^= s << 17;
        let x = 3 + (s % (w as u64 - 6)) as usize;
        let mut r = [0f64; NT];
        for (i, &(dy, dx)) in OFFS.iter().enumerate() { r[i] = fetch(d, w, y, x, dy, dx) as f64; }
        r[12] = 1.0;
        rows.push(r); tgt.push(d[y * w + x] as f64);
    }
    let mut wt = vec![1.0f64; nsamp];
    let mut best: Option<Vec<f64>> = None;
    for _ in 0..8 {
        let mut a = vec![vec![0f64; NT]; NT];
        let mut b = vec![0f64; NT];
        for (k, r) in rows.iter().enumerate() {
            let ww = wt[k];
            for i in 0..NT {
                b[i] += ww * r[i] * tgt[k];
                for j in 0..=i { a[i][j] += ww * r[i] * r[j]; }
            }
        }
        for i in 0..NT { for j in i + 1..NT { a[i][j] = a[j][i]; } }
        let tr: f64 = (0..NT).map(|i| a[i][i]).sum::<f64>() / NT as f64;
        for i in 0..NT { a[i][i] += 1e-9 * tr + 1e-6; }
        match solve(a, b) {
            Some(sol) => {
                for (k, r) in rows.iter().enumerate() {
                    let p: f64 = (0..NT).map(|i| sol[i] * r[i]).sum();
                    wt[k] = 1.0 / (tgt[k] - p).abs().max(1.0);
                }
                best = Some(sol);
            }
            None => break,
        }
    }
    if let Some(sol) = best { for i in 0..NT { out[i] = (sol[i] * 65536.0).round().clamp(-2e9, 2e9) as i32; } }
    out
}

pub fn encode_plane(d: &[u16], w: usize, h: usize, vmax: u32) -> Vec<u8> {
    let wts = fit_weights(d, w, h);
    let n = w * h;
    let mut pred = vec![0u16; n];
    let mut ares = vec![0u16; n];
    for y in 0..h { for x in 0..w {
        let p = predict(d, w, y, x, &wts, vmax as i64);
        pred[y * w + x] = p as u16;
        ares[y * w + x] = (d[y * w + x] as i32 - p).unsigned_abs().min(65535) as u16;
    } }
    let mut ps: Vec<u32> = pred.iter().step_by(7).map(|&v| v as u32).collect(); ps.sort_unstable();
    let mut levth = [0u32; NLEV - 1];
    for i in 1..NLEV { levth[i - 1] = if ps.is_empty() { 0 } else { ps[ps.len() * i / NLEV] }; }
    let mut es: Vec<u32> = Vec::with_capacity(n / 7 + 1);
    for y in 0..h { for x in (y % 7..w).step_by(7) { es.push(energy(&ares, w, y, x)); } }
    es.sort_unstable();
    let mut eth = [0u32; NE - 1];
    for i in 1..NE { eth[i - 1] = if es.is_empty() { 0 } else { es[es.len() * i / NE] }; }
    let mut enc = rc::Enc::new();
    let mut model = Model::new();
    for y in 0..h { for x in 0..w {
        let p = pred[y * w + x] as i32;
        let lev = bucket(&levth, p as u32);
        let e = bucket(&eth, energy(&ares, w, y, x));
        let sc = signctx(d, w, y, x, p);
        code_residual(&mut enc, &mut model, lev * NE + e, sc, d[y * w + x] as i32 - p);
    } }
    let payload = enc.finish();
    let mut o = Vec::new();
    wr32(&mut o, w as u32); wr32(&mut o, h as u32); wr32(&mut o, vmax);
    for v in wts { wr32(&mut o, v as u32); }
    for v in levth { wr32(&mut o, v); }
    for v in eth { wr32(&mut o, v); }
    wr32(&mut o, payload.len() as u32);
    o.extend_from_slice(&payload);
    o
}
/// Decodes one plane, whose size must be the expected one.
pub fn decode_plane(b: &[u8], w: usize, h: usize) -> Res<Vec<u16>> {
    let mut r = Reader::new(b);
    if (r.u32()? as usize, r.u32()? as usize) != (w, h) { return Err(BAD); }
    let vmax = r.u32()? as i64;
    if vmax > 65535 { return Err(BAD); }
    let mut wts = [0i32; NT]; for v in &mut wts { *v = r.u32()? as i32; }
    let mut levth = [0u32; NLEV - 1]; for v in &mut levth { *v = r.u32()?; }
    let mut eth = [0u32; NE - 1]; for v in &mut eth { *v = r.u32()?; }
    let mut dec = rc::Dec::new(r.blob()?);
    let mut model = Model::new();
    let mut d = vec![0u16; w * h];
    let mut ares = vec![0u16; w * h];
    for y in 0..h { for x in 0..w {
        let pr = predict(&d, w, y, x, &wts, vmax);
        let lev = bucket(&levth, pr as u32);
        let e = bucket(&eth, energy(&ares, w, y, x));
        let sc = signctx(&d, w, y, x, pr);
        let r = code_residual(&mut dec, &mut model, lev * NE + e, sc, 0);
        let v = pr + r;
        d[y * w + x] = v as u16;
        ares[y * w + x] = r.unsigned_abs().min(65535) as u16;
    } }
    Ok(d)
}
