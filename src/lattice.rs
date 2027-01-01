//! Value lattice v = c + g*k: removes the common factor and offset of 16-bit samples, with a list of exceptions.
use crate::io::{unzl, zl, Reader, Res, BAD};

fn gcd(a: u32, b: u32) -> u32 { if b == 0 { a } else { gcd(b, a % b) } }

/// Dominant value lattice v = c + g*k. Cameras often left-shift 12/14-bit samples, but in-camera
/// defect correction leaves a few pixels off the lattice, so an exact gcd is too strict.
/// Maximises (bits saved by dividing by g) - (approximate cost of listing the exceptions).
pub fn find_lattice(vals: &[u16]) -> (u32, u32) {
    const EXC_BITS: f64 = 32.0;
    let mut hist = vec![0u32; 65536];
    for &v in vals { hist[v as usize] += 1; }
    let v0 = vals[0] as u32;
    let mut g0 = 0u32;
    for (v, &n) in hist.iter().enumerate() { if n > 0 { g0 = gcd(g0, (v as u32).abs_diff(v0)); } }
    if g0 == 0 { return (1, 0); } // constant image
    let n = vals.len() as f64;
    let mut best = (g0, v0 % g0);
    let mut best_gain = n * (g0 as f64).log2();
    let mut res = vec![0u32; 256];
    for g in (2..=256u32).filter(|g| g % g0 == 0 && *g > g0) {
        res[..g as usize].fill(0);
        for (v, &cnt) in hist.iter().enumerate() { res[v % g as usize] += cnt; }
        let (c, &m) = res[..g as usize].iter().enumerate().max_by_key(|&(i, &m)| (m, std::cmp::Reverse(i))).unwrap();
        let exc = n - m as f64;
        // Above 1 % exceptions this is not a lattice but a value distribution: leave it to the entropy coder.
        if exc > 0.01 * n { continue; }
        let gain = n * (g as f64).log2() - exc * EXC_BITS;
        if gain > best_gain { best_gain = gain; best = (g, c as u32); }
    }
    best
}
/// Off-lattice pixels: count, then (varint position delta, u16 wrapping difference), zlib-packed.
pub fn pack_exceptions(vals: &[u16], k: &[u16], g: u32, c0: u32) -> Vec<u8> {
    let mut raw = Vec::new();
    let mut last = 0usize;
    for (i, (&v, &q)) in vals.iter().zip(k).enumerate() {
        let diff = v.wrapping_sub((q as u32 * g + c0) as u16);
        if diff != 0 {
            let mut d = i - last; last = i;
            while d >= 128 { raw.push((d & 127) as u8 | 128); d >>= 7; }
            raw.push(d as u8);
            raw.extend_from_slice(&diff.to_le_bytes());
        }
    }
    if raw.is_empty() { raw } else { zl(&raw) }
}
pub fn apply_exceptions(out: &mut [u16], packed: &[u8]) -> Res<()> {
    if packed.is_empty() { return Ok(()); }
    let raw = unzl(packed, out.len().saturating_mul(12))?;
    let (mut r, mut i) = (Reader::new(&raw), 0usize);
    while !r.is_empty() {
        i = i.checked_add(r.varint()?).ok_or(BAD)?;
        let v = out.get_mut(i).ok_or(BAD)?;
        *v = v.wrapping_add(r.u16()?);
    }
    Ok(())
}
