//! Experiment: ideal adaptive cost (-log2 p, no coder) of ideas on top of the max level, one 512-row band, planes coded in order.
//! usage: ideas file...   Columns are cumulative or diagnostic variants, see VAR.
use fitszip::float::{fit, parallel};
use std::fs;
const P: usize = 5;
const F_RLS: u32 = 1; // second stage: recursive least squares on residual features (row, column, other planes)
const F_PAR: u32 = 2; // two parametric distributions (Gaussian, logistic) as extra mixer inputs
const F_SEL: u32 = 4; // mixer weights selected by local energy
const F_APM: u32 = 8; // final probability refinement
const F_WARM: u32 = 16; // diagnostic: code the band twice, count only the second pass (learning cost)
const VAR: [(&str, u32); 8] = [("max", 0), ("+rls", 1), ("+par", 2), ("+sel", 4), ("+apm", 8), ("rls+par", 3), ("all", 15), ("max warm", 16)];
fn taps() -> Vec<(isize, isize)> { let mut t = vec![]; for y in -5..=0isize { for x in -5..=5isize { if (y < 0 || x < 0) && y * y + x * x <= 26 { t.push((y, x)); } } } t }
fn sq(x: f32) -> f32 { 1.0 / (1.0 + (-x).exp()) }
fn st(p: f32) -> f32 { (p / (1.0 - p)).ln() }
fn lg4(v: f32) -> usize { ((v * 16.0 + 1.0).log2() * 4.0) as usize }
/// Upper tail of the standard normal (Abramowitz-Stegun 7.1.26 form).
fn q(x: f32) -> f32 { let a = x.abs() / 1.41421356; let t = 1.0 / (1.0 + 0.3275911 * a); let r = 0.5 * t * (0.254829592 + t * (-0.284496736 + t * (1.421413741 + t * (-1.453152027 + t * 1.061405429)))) * (-a * a).exp(); if x < 0.0 { 1.0 - r } else { r } }
const SIDE: usize = 65; const NODES: usize = 1 + 2 * SIDE;
struct Mix { fl: u32, n: usize, t: Vec<Vec<(f32, u16)>>, w: Vec<Vec<f32>>, apm: Vec<f32>, idx: [usize; 4], sel: usize, bits: f64, mu: f32, sd: f32 }
impl Mix {
    fn new(sizes: [usize; 4], fl: u32) -> Self {
        let n = if fl & F_PAR > 0 { 6 } else { 4 };
        Mix { fl, n, t: sizes.iter().map(|s| vec![(0.5, 0); s * NODES]).collect(), w: vec![vec![1.0 / n as f32; NODES * n]; 12], apm: (0..NODES * 33).map(|i| sq(((i % 33) as f32 - 16.0) / 2.0)).collect(), idx: [0; 4], sel: 0, bits: 0.0, mu: 0.0, sd: 1.0 }
    }
    /// lo/hi: P(event) = tail(a)/tail(b) style ratio is supplied for both parametric laws.
    fn code(&mut self, node: usize, bit: bool, par: [f32; 2]) {
        let n = self.n; let mut x = [0f32; 6];
        for i in 0..4 { x[i] = st(self.t[i][self.idx[i] * NODES + node].0.clamp(0.0002, 0.9998)); }
        if n == 6 { for i in 0..2 { x[4 + i] = st(par[i].clamp(0.0005, 0.9995)); } }
        let w = &mut self.w[self.sel][node * n..][..n];
        let s: f32 = (0..n).map(|i| w[i] * x[i]).sum();
        let p = sq(s).clamp(0.0004, 0.9996);
        let mut pf = p;
        if self.fl & F_APM > 0 {
            let u = s.clamp(-7.99, 7.99) * 2.0 + 16.0; let k = u as usize; let f = u - k as f32; let a = &mut self.apm[node * 33..][..33];
            pf = ((a[k] * (1.0 - f) + a[k + 1] * f) * 0.5 + p * 0.5).clamp(0.0004, 0.9996);
            let j = if f > 0.5 { k + 1 } else { k }; a[j] += (bit as u32 as f32 - a[j]) * 0.005;
        }
        self.bits -= if bit { pf } else { 1.0 - pf }.log2() as f64;
        let e = bit as u32 as f32 - p;
        for i in 0..n { w[i] += 0.0007 * e * x[i]; }
        for i in 0..4 { let c = &mut self.t[i][self.idx[i] * NODES + node]; let r = (1.0 / (c.1 as f32 + 1.6)).max(0.001); c.1 = c.1.saturating_add(1); c.0 += (bit as u32 as f32 - c.0) * r; }
    }
    fn tail(&self, t: f32) -> [f32; 2] { if self.fl & F_PAR == 0 { return [1.0; 2]; } [q(t / self.sd) + 1e-7, sq(-t / (self.sd * 0.5513)) + 1e-7] }
    fn value(&mut self, x: i32) {
        let f = self.mu.floor() as i32; let fr = self.mu - f as f32;
        let up = x > f;
        self.code(0, up, self.tail(0.5 - fr));
        let d = (if up { x - f - 1 } else { f - x }) as u32 + 1;
        // distance of the lower edge of d = v from mu, on this side
        let edge = |v: u32| if up { v as f32 - 0.5 - fr } else { v as f32 - 1.5 + fr };
        let rat = |a: [f32; 2], b: [f32; 2]| [a[0] / b[0], a[1] / b[1]];
        let k = 31 - d.leading_zeros(); let o = if up { 1 } else { 1 + SIDE };
        let mut i = 0;
        while i < 16 { let r = rat(self.tail(edge(2 << i)), self.tail(edge(1 << i))); self.code(o + i as usize, k > i, r); if k <= i { break; } i += 1; }
        let mut node = 1usize; let mut v = 1u32; let mut left = k;
        while left > 0 && node < 4 {
            left -= 1; let b = (d >> left) & 1 == 1;
            let (a, m, z) = (self.tail(edge((2 * v) << left)), self.tail(edge((2 * v + 1) << left)), self.tail(edge((2 * v + 2) << left)));
            let r = [(m[0] - z[0]).max(1e-9) / (a[0] - z[0]).max(2e-9), (m[1] - z[1]).max(1e-9) / (a[1] - z[1]).max(2e-9)];
            self.code(o + 17 + (k as usize - 1) * 3 + node - 1, b, r); node = node * 2 + b as usize; v = v * 2 + b as u32;
        }
        self.bits += left as f64;
    }
}
const NF: usize = 16;
/// Recursive least squares with forgetting.
struct Rls { p: Box<[[f32; NF]; NF]>, t: [f32; NF] }
impl Rls {
    fn new() -> Self { let mut p = Box::new([[0.0; NF]; NF]); for i in 0..NF { p[i][i] = 0.01; } Rls { p, t: [0.0; NF] } }
    fn pred(&self, x: &[f32; NF]) -> f32 { (0..NF).map(|i| self.t[i] * x[i]).sum() }
    fn upd(&mut self, x: &[f32; NF], e: f32) {
        const L: f32 = 0.99998;
        let mut k = [0f32; NF]; for i in 0..NF { k[i] = (0..NF).map(|j| self.p[i][j] * x[j]).sum(); }
        let d = L + (0..NF).map(|i| x[i] * k[i]).sum::<f32>();
        for i in 0..NF { self.t[i] += k[i] / d * e; }
        for i in 0..NF { for j in 0..=i { let v = ((self.p[i][j] - k[i] * k[j] / d) / L).clamp(-1e3, 1e3); self.p[i][j] = v; self.p[j][i] = v; } }
    }
}
/// First-stage prediction of every pixel; borders as in int16.rs.
fn stage1(v: &[u16], w: usize, h: usize) -> Vec<f32> {
    let tp = taps(); let nt = tp.len(); let n = 40_000;
    let at = |y: usize, x: isize| (if x < 0 { if y == 0 { 0 } else { v[(y - 1) * w] } } else { v[y * w + (x as usize).min(w - 1)] }) as f64;
    let mut s = 0x9E3779B97F4A7C15u64; let mut next = || { s ^= s << 13; s ^= s >> 7; s ^= s << 17; s >> 8 };
    let (mut rows, mut tg) = (Vec::with_capacity(n * nt), vec![]);
    for _ in 0..n { let y = P + (next() % (h - P) as u64) as usize; let x = (next() % w as u64) as isize; for &(dy, dx) in &tp { rows.push(at((y as isize + dy) as usize, x + dx)); } tg.push(at(y, x)); }
    let c = fit(&rows, &tg, nt, nt).unwrap().0;
    let mut o = vec![0f32; w * h];
    for y in 0..h { for x in 0..w { let mut m = c[nt]; if y < P { m = if x > 0 || y == 0 { at(y, x as isize - 1) } else { at(y - 1, 0) }; } else { for (&(dy, dx), &k) in tp.iter().zip(&c) { m += at((y as isize + dy) as usize, x as isize + dx) * k; } } o[y * w + x] = m.clamp(0.0, 65535.0) as f32; } }
    o
}
fn run(pl: &[Vec<u16>], mu1: &[Vec<f32>], w: usize, h: usize, fl: u32) -> f64 {
    let mut res: Vec<Vec<f32>> = vec![]; let mut bits = 0.0;
    for (k, v) in pl.iter().enumerate() {
        let mut lv = v.clone(); lv.sort_unstable(); let lev: Vec<f32> = (1..24).map(|i| lv[v.len() * i / 24] as f32).collect();
        // clipping scale for the second stage: robust spread of a sample of first-stage errors
        let mut a: Vec<f32> = (0..20000).map(|i| { let j = i * (v.len() / 20000); (v[j] as f32 - mu1[k][j]).abs() }).collect(); a.sort_by(f32::total_cmp); let sd0 = (1.48 * a[10000]).max(0.3);
        let clip = |e: f32| (e / sd0).clamp(-3.0, 3.0);
        let mut m = Mix::new([512, 24, 512, 8 * 43], fl);
        let mut sc = vec![(sd0, 0u32); 24 * 160];
        for pass in 0..if fl & F_WARM > 0 { 2 } else { 1 } {
            if pass == 1 { m.bits = 0.0; }
            let mut e1 = vec![0f32; w * h]; // clipped first-stage residuals
            let mut ae = vec![vec![0f32; w + 6]; 4];
            let mut col = vec![0f32; w]; let mut col2 = vec![0f32; w];
            let rm: Vec<Vec<f32>> = res.iter().map(|r| r.chunks(w).map(|c| c.iter().sum::<f32>() / w as f32).collect()).collect();
            let mut rls = Rls::new(); let mut prev = 0f32;
            for y in 0..h {
                let mut run = 0f32; let edge = ae[1][3]; ae[0][..3].fill(edge);
                for x in 0..w {
                    let i = y * w + x; let mut f = [0f32; NF];
                    let mut mu = mu1[k][i];
                    if fl & F_RLS > 0 {
                        f[0] = 10.0 * run / (x as f32 + 100.0); f[1] = 3.0 * col[x]; f[2] = 3.0 * col2[x]; f[3] = 3.0 * prev;
                        let g = |o: usize, dy: isize, dx: isize| { let (yy, xx) = (y as isize + dy, x as isize + dx); if yy < 0 || xx < 0 || yy >= h as isize || xx >= w as isize { 0.0 } else { res[o][yy as usize * w + xx as usize] } };
                        match k {
                            0 => {}
                            1 => { f[4] = 10.0 * rm[0][y]; f[5] = g(0, 0, 0); f[6] = g(0, 0, 1); f[7] = g(0, -1, 0) + g(0, -1, 1); f[8] = g(0, 1, 0) + g(0, 1, 1); f[9] = g(0, 0, -1) + g(0, 0, 2); }
                            2 => { f[5] = g(0, 0, 0); f[6] = g(0, 1, 0); f[7] = g(1, 0, 0) + g(1, 1, 0); f[8] = g(1, 0, -1) + g(1, 1, -1); f[9] = g(0, 0, -1) + g(0, 0, 1) + g(0, 1, -1) + g(0, 1, 1); f[10] = g(0, -1, 0) + g(0, 2, 0); }
                            _ => { f[4] = 10.0 * rm[2][y]; f[5] = g(1, 0, 0); f[6] = g(1, 1, 0); f[7] = g(2, 0, 0); f[8] = g(2, 0, 1); f[9] = g(0, 0, 0) + g(0, 0, 1) + g(0, 1, 0) + g(0, 1, 1); f[10] = g(1, 0, -1) + g(1, 0, 1) + g(1, 1, -1) + g(1, 1, 1); f[11] = g(2, -1, 0) + g(2, -1, 1) + g(2, 1, 0) + g(2, 1, 1); }
                        }
                        if y >= P { mu = (mu + rls.pred(&f).clamp(-1.0, 1.0) * sd0).clamp(0.0, 65535.0); }
                    }
                    let near = 2.0 * (ae[0][x + 2] + ae[1][x + 3]) + ae[0][x + 1] + ae[1][x + 2] + ae[1][x + 4] + ae[2][x + 3];
                    let wide: f32 = (1..4).map(|r| ae[r][x..x + 7].iter().sum::<f32>()).sum::<f32>() + ae[0][x] + ae[0][x + 1] + ae[0][x + 2];
                    let l = lev.partition_point(|&t| t <= mu); let fr = ((mu - mu.floor()) * 4.0) as usize;
                    let (ln, lw) = (lg4(near * 4.0).min(127), lg4(wide * 4.0).min(127));
                    m.idx = [ln * 4 + fr, l, lw * 4 + fr, l / 3 * 43 + (lw / 3).min(42)];
                    m.sel = if fl & F_SEL > 0 { (l / 6).min(3) * 3 + (if near < 5.0 * sd0 { 0 } else if near < 8.0 * sd0 { 1 } else { 2 }) } else { 0 };
                    let q = &mut sc[l * 160 + (lg4(near / 8.0 + wide / 24.0)).min(159)]; m.mu = mu; m.sd = q.0.max(0.2);
                    m.value(v[i] as i32);
                    let r = v[i] as f32 - mu; ae[0][x + 3] = r.abs();
                    q.1 += 1; let rt = (1.0 / (q.1 as f32 + 4.0)).max(0.002); q.0 += (r.abs().min(6.0 * q.0 + 1.0) * 1.2533 - q.0) * rt;
                    let c = clip(v[i] as f32 - mu1[k][i]); e1[i] = c; run += c;
                    if fl & F_RLS > 0 && y >= P { let e = clip(v[i] as f32 - mu1[k][i]) - rls.pred(&f); rls.upd(&f, e); }
                    let n = (y + 1).min(256) as f32; col[x] += (c - col[x]) / (n + 8.0); col2[x] += (c - col2[x]) / 24.0;
                }
                prev = run / w as f32 * 3.0;
                let z = ae[0][w + 2]; ae[0][w + 3..].fill(z); ae.rotate_right(1);
            }
            if pass == 0 { res.push(e1); }
        }
        bits += m.bits;
    }
    bits / (w * h * pl.len()) as f64
}
fn main() {
    println!("{:34} {}", "file", VAR.map(|v| format!("{:>9}", v.0)).join(""));
    for f in std::env::args().skip(1) {
        let b = fs::read(&f).unwrap();
        let mut n = [0usize; 2]; let mut bay = false; let mut o = 0;
        loop { let c = std::str::from_utf8(&b[o..o + 80]).unwrap(); o += 80; for (i, k) in ["NAXIS1  ", "NAXIS2  "].iter().enumerate() { if c.starts_with(k) { n[i] = c[10..].split('/').next().unwrap().trim().parse().unwrap(); } } bay |= c.starts_with("BAYERPAT"); if c.starts_with("END     ") { break; } }
        o = o.div_ceil(2880) * 2880;
        let all: Vec<u16> = b[o..o + n[0] * n[1] * 2].chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]]) ^ 0x8000).collect();
        let g = [16u16, 8, 4, 2, 1].into_iter().find(|g| all.iter().filter(|&&v| v % g == 0).count() * 100 > all.len() * 99).unwrap();
        let (s, np) = if bay { (2, 4) } else { (1, 1) }; let (w, h) = (n[0] / s, 512); let y0 = n[1] / s / 2 - 256;
        let pl: Vec<Vec<u16>> = (0..np).map(|k| (0..w * h).map(|i| all[((y0 + i / w) * s + k / 2) * n[0] + (i % w) * s + k % 2] / g).collect()).collect();
        let mu = parallel(np, |k| stage1(&pl[k], w, h));
        let r = parallel(VAR.len(), |i| run(&pl, &mu, w, h, VAR[i].1));
        let name = f.rsplit('/').next().unwrap();
        println!("{:34} {:9.4}{}", &name[..name.len().min(34)], r[0], r[1..].iter().map(|x| format!("{:8.2}%", 100.0 * (x / r[0] - 1.0))).collect::<String>());
    }
}
