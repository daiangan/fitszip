//! Experiment: ideal adaptive code length (-log2 p, no coder) of 16-bit planes with logistic mixing.
//! Reports: 24 taps + single context | 24 taps + mixing | wide taps + mixing | both predictions averaged by local error + mixing.
use fitszip::float::{bands, fit, parallel};
use std::fs;
const P: usize = 5;
fn taps(r: isize, up: isize, maxd: f64) -> Vec<(isize, isize)> {
    let mut t = vec![];
    for dy in -up..=0 { for dx in -r..=r { if (dy < 0 || dx < 0) && ((dy * dy + dx * dx) as f64).sqrt() <= maxd { t.push((dy, dx)); } } }
    t
}
fn sq(x: f32) -> f32 { 1.0 / (1.0 + (-x).exp()) }
fn st(p: f32) -> f32 { (p / (1.0 - p)).ln() }
fn lg4(v: f32) -> usize { ((v + 1.0).log2() * 4.0) as usize }
struct Mix { n: usize, t: Vec<Vec<(f32, u16)>>, w: Vec<f32>, idx: Vec<usize>, x: Vec<f32>, bits: f64, single: bool }
const NODES: usize = 160;
impl Mix {
    fn new(sizes: &[usize], single: bool) -> Self {
        let n = sizes.len();
        Mix { n, t: sizes.iter().map(|s| vec![(0.5, 0); s * NODES]).collect(), w: vec![if single { 1.0 } else { 1.0 / n as f32 }; NODES * (n + 1)], idx: vec![0; n], x: vec![0.0; n + 1], bits: 0.0, single }
    }
    fn code(&mut self, node: usize, bit: bool) {
        let n = if self.single { 1 } else { self.n };
        let w = &mut self.w[node * (self.n + 1)..][..self.n + 1];
        let mut s = 0.0;
        for i in 0..n { self.x[i] = st(self.t[i][self.idx[i] * NODES + node].0.clamp(0.0005, 0.9995)); s += w[i] * self.x[i]; }
        let p = sq(s).clamp(0.0002, 0.9998);
        self.bits -= if bit { p } else { 1.0 - p }.log2() as f64;
        let e = bit as u32 as f32 - p;
        if !self.single { for i in 0..n { w[i] += 0.002 * e * self.x[i]; } }
        for i in 0..n {
            let c = &mut self.t[i][self.idx[i] * NODES + node];
            let r = (1.0 / (c.1 as f32 + 1.6)).max(1.0 / 400.0); c.1 = c.1.saturating_add(1);
            c.0 += (bit as u32 as f32 - c.0) * r;
        }
    }
    /// x relative to prediction mu: side of floor(mu), then distance (0..) as class + mantissa (3 top bits modelled).
    fn value(&mut self, x: i32, mu: f32) {
        let f = mu.floor() as i32;
        let up = x > f; self.code(0, up);
        let d = (if up { x - f - 1 } else { f - x }) as u32;
        let k = (32 - (d + 1).leading_zeros()) as usize - 1; // class of d+1
        let side = if up { 0 } else { 76 };
        for i in 0..17 { if i > 14 { self.bits += 1.0; } else { self.code(1 + side + i, k > i); } if k <= i { break; } }
        let m = (d + 1) - (1 << k);
        let mut node = 1usize;
        for i in 0..k { let b = (m >> (k - 1 - i)) & 1 == 1; if i < 2 && k < 15 { self.code(16 + side + (k - 1) * 4 + node, b); node = node * 2 + b as usize; } else { self.bits += 1.0; } }
    }
}
fn plane(v: &[u16], w: usize, h: usize, seed: u64) -> [f64; 4] {
    let stv = w + 2 * P;
    let mut b = vec![0f32; stv * (h + P)];
    for y in 0..h { let s = (y + P) * stv; for x in 0..w { b[s + P + x] = v[y * w + x] as f32; } let (l, r) = (if y > 0 { b[s - stv + P] } else { 0.0 }, b[s + P + w - 1]); b[s..s + P].fill(l); b[s + P + w..s + stv].fill(r); }
    let sets = [taps(3, 3, 9.0), taps(5, 5, 5.1)];
    let mut s = 0x9E3779B97F4A7C15u64 ^ (seed + 1);
    let mut next = || { s ^= s << 13; s ^= s >> 7; s ^= s << 17; s >> 8 };
    let mut mus: Vec<Vec<f32>> = vec![];
    let mut lev: Vec<f32> = vec![];
    for t in &sets {
        let off: Vec<isize> = t.iter().map(|&(dy, dx)| dy * stv as isize + dx).collect();
        let n = 40_000.min((h - P) * w);
        let (mut rows, mut tg) = (vec![], vec![]);
        for _ in 0..n { let y = P + (next() % (h - P) as u64) as usize; let pos = (y + P) * stv + P + (next() % w as u64) as usize; for o in &off { rows.push(b[(pos as isize + o) as usize] as f64); } tg.push(b[pos] as f64); }
        let c = fit(&rows, &tg, off.len(), off.len()).map(|x| x.0).unwrap_or_else(|| { let mut z = vec![0.0; off.len() + 1]; z[off.len() - 1] = 1.0; z });
        if lev.is_empty() { lev = tg.iter().map(|&x| x as f32).collect(); lev.sort_by(f32::total_cmp); }
        let mut mu = vec![0f32; w * h];
        for y in 0..h { for x in 0..w { let pos = (y + P) * stv + P + x;
            mu[y * w + x] = if y < P { b[if x > 0 || y == 0 { pos - 1 } else { pos - stv }] } else { let mut a = *c.last().unwrap(); for (o, q) in off.iter().zip(&c) { a += b[(pos as isize + o) as usize] as f64 * q; } a.clamp(0.0, 65535.0) as f32 }; } }
        mus.push(mu);
    }
    let q: Vec<f32> = (1..48).map(|i| lev[lev.len() * i / 48]).collect();
    // third prediction: average weighted by inverse local squared error
    let mut out = [0f64; 4];
    let run = |mode: usize| -> f64 {
        let mut m = Mix::new(&[80 * 4, 48 * 3, 90 * 4, 16 * 24, 40 * 40], mode == 0);
        let mut e = vec![0f32; stv * (h + P)]; // |error| with padding
        let mut ee = [vec![0f32; stv * (h + P)], vec![0f32; stv * (h + P)]];
        for y in 0..h { for x in 0..w {
            let i = y * w + x; let pos = (y + P) * stv + P + x;
            let mu = match mode { 0 | 1 => mus[0][i], 2 => mus[1][i], _ => {
                let g = |a: &Vec<f32>| a[pos - 1] + a[pos - stv] + a[pos - 2] + a[pos - 2 * stv] + a[pos - stv - 1] + a[pos - stv + 1] + 0.02;
                let (a, c) = (1.0 / g(&ee[0]), 1.0 / g(&ee[1])); (mus[0][i] * a + mus[1][i] * c) / (a + c) } };
            let near = 2.0 * (e[pos - 1] + e[pos - stv]) + e[pos - 2] + e[pos - stv - 1] + e[pos - stv + 1] + e[pos - 2 * stv];
            let mut wide = 0.0; for dy in 1..=3 { for dx in 0..7 { wide += e[pos - dy * stv + dx - 3]; } } wide += e[pos - 1] + e[pos - 2] + e[pos - 3];
            let fr = ((mu - mu.floor()) * 4.0) as usize;
            let l = q.partition_point(|&t| t <= mu);
            m.idx[0] = lg4(near).min(79) * 4 + fr;
            m.idx[1] = l * 3 + if x % 2 == 0 { 0 } else { 1 };
            m.idx[2] = lg4(wide).min(89) * 4 + fr;
            m.idx[3] = l / 3 * 24 + (lg4(wide) / 3).min(23);
            m.idx[4] = lg4(e[pos - 1]).min(39) * 40 + lg4(e[pos - stv]).min(39);
            m.value(v[i] as i32, mu);
            e[pos] = (v[i] as f32 - mu).abs();
            if mode == 3 { for k in 0..2 { let d = v[i] as f32 - mus[k][i]; ee[k][pos] = d * d; } }
        } let s = (y + P) * stv; let (l, r) = (e[s + P], e[s + P + w - 1]); e[s + P + w..s + stv].fill(r); if y + 1 < h { e[s + stv..s + stv + P].fill(l); } }
        m.bits
    };
    for (k, o) in out.iter_mut().enumerate() { *o = run(k); }
    out
}
fn main() {
    for f in std::env::args().skip(1) {
        let d = fs::read(&f).unwrap();
        let (mut p, mut w, mut h, mut bayer) = (0, 0usize, 0usize, false);
        loop { let c = std::str::from_utf8(&d[p..p + 80]).unwrap(); p += 80; let v = || c[10..].split('/').next().unwrap().trim().parse().unwrap();
            if c.starts_with("NAXIS1 ") { w = v() } else if c.starts_with("NAXIS2 ") { h = v() } else if c.starts_with("BAYERPAT") { bayer = true } else if c.starts_with("END ") { break } }
        let o = p.div_ceil(2880) * 2880;
        let v: Vec<u16> = d[o..o + w * h * 2].chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]]) ^ 0x8000).collect();
        let g = [16u16, 8, 4, 2].into_iter().find(|g| v.iter().filter(|x| *x % g != 0).count() * 100 < v.len()).unwrap_or(1);
        let s = if bayer { 2 } else { 1 }; let (pw, ph) = (w / s, h / s);
        // every other band only: enough for a comparison, half the time
        let jobs: Vec<(usize, (usize, usize))> = (0..s * s).flat_map(|c| bands(ph).into_iter().step_by(2).map(move |b| (c, b))).collect();
        let r = parallel(jobs.len(), |j| { let (c, (y0, y1)) = jobs[j]; let mut t = vec![]; for y in y0..y1 { for x in 0..pw { t.push(v[(s * y + c / s) * w + s * x + c % s] / g); } }
            let q = plane(&t, pw, y1 - y0, j as u64);
            // same bands with the current engines
            let mut fx = vec![]; for z in &t { fx.extend_from_slice(&(*z as f32).to_be_bytes()); }
            let old = fitszip::fast::encode_plane(&t, pw, y1 - y0, *t.iter().max().unwrap() as u32).len() as f64 * 8.0;
            (t.len(), old, fitszip::float::encode(&fx, pw, y1 - y0, 1, None).len() as f64 * 8.0, q) });
        let n: usize = r.iter().map(|x| x.0).sum(); let z = |k: f64| k / n as f64;
        print!("{:42} v0.4 {:.3} float {:.3} |", &f[f.len().saturating_sub(42)..], z(r.iter().map(|x| x.1).sum()), z(r.iter().map(|x| x.2).sum()));
        for k in 0..4 { print!(" {:.3}", z(r.iter().map(|x| x.3[k]).sum())); } println!();
    }
}
