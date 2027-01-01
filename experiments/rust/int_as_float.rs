//! Experiment: code the lattice indices of a 16-bit FITS with the float engine (bands, 24 taps, cross-plane).
//! Usage: int_as_float g in.fits...   Prints bpp with and without Bayer split order variants.
use std::fs;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    for f in &a[1..] {
        let d = fs::read(f).unwrap();
        let (mut p, mut w, mut h, mut bayer) = (0, 0usize, 0usize, false);
        loop {
            let c = std::str::from_utf8(&d[p..p + 80]).unwrap(); p += 80;
            let v = || c[10..].split('/').next().unwrap().trim().parse().unwrap();
            if c.starts_with("NAXIS1 ") { w = v() } else if c.starts_with("NAXIS2 ") { h = v() } else if c.starts_with("BAYERPAT") { bayer = true } else if c.starts_with("END ") { break }
        }
        let o = p.div_ceil(2880) * 2880;
        let v: Vec<u16> = d[o..o + w * h * 2].chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]]) ^ 0x8000).collect();
        let g = [16u16, 8, 4, 2].into_iter().find(|g| v.iter().filter(|x| *x % g != 0).count() * 100 < v.len()).unwrap_or(1);
        let size = |order: &[(usize, usize)], joint: bool| {
            let mut t = 0;
            let mut px = Vec::new();
            let (s, pw, ph) = if order.len() == 4 { (2, w / 2, h / 2) } else { (1, w, h) };
            for &(i, j) in order {
                for y in 0..ph { for x in 0..pw { px.extend_from_slice(&((v[(s * y + i) * w + s * x + j] / g) as f32).to_be_bytes()); } }
                if !joint { t += fitszip::float::encode(&px, pw, ph, 1, None).len(); px.clear(); }
            }
            if joint { t = fitszip::float::encode(&px, pw, ph, order.len(), None).len(); }
            t as f64 * 8.0 / (w * h) as f64
        };
        let now = fitszip::compress(&d, fitszip::Level::Fast).len() as f64 * 8.0 / (w * h) as f64;
        let name = &f[f.len().saturating_sub(45)..];
        if bayer {
            println!("{name} g={g} v0.4 {now:.3} | planes alone {:.3} | cross 00,01,10,11 {:.3} | cross 01,10,00,11 {:.3}",
                size(&[(0,0),(0,1),(1,0),(1,1)], false), size(&[(0,0),(0,1),(1,0),(1,1)], true), size(&[(0,1),(1,0),(0,0),(1,1)], true));
        } else { println!("{name} g={g} v0.4 {now:.3} | float engine {:.3}", size(&[(0, 0)], true)); }
    }
}
