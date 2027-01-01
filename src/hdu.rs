//! Mode 4 (v0.6, extended in v0.7): walks every HDU of a FITS file. Image data units of any BITPIX and dimension go to the pixel coders;
//! binary tables are byte-transposed by row; headers, padding and anything else share one zlib stream.
//!
//! Body: u32 number of blocks | per block: u64 "other" bytes before it, u32 length, block | zlib of the other bytes.
//! Block: conversion byte | its parameters | layout byte | w, h, planes (u32) | coder byte | coder payload.
//! Conversions turn any sample type into u16 or f32 without loss, so only two families of pixel coders are needed.
use crate::{fast::{decode_plane, encode_plane}, float::{self, parallel, BitReader, BitWriter}, int16, io::{put_blob, put_varint, unzl, volume, wr32, zl, Reader, Res, BAD}, lattice::{apply_exceptions, find_lattice, pack_exceptions}, rc::{self, Bit}, Error, Level};
use std::collections::{HashMap, HashSet};

// conversions
const BYTES: u8 = 0; // element size | zlib of byte-shuffled data (no layout or coder)
const I16: u8 = 1;
const U8: u8 = 2;
const I32: u8 = 3; // base, shift, low bits, exceptions
const SCALED: u8 = 4; // float = (k + base) * 2^-e: element size, e, base
const F32: u8 = 5;
const F64_AS_F32: u8 = 6; // every value is exactly an f32
const F64_SPLIT: u8 = 7; // f32 truncation + the 29 low mantissa bits
const I32_AS_F32: u8 = 8; // |v| <= 2^24
// since v0.7
const MASKED: u8 = 9; // up to 3 special sample values and a map of where they are, then a block for the rest
const PALETTE: u8 = 10; // element size, sorted table of the distinct values, indices as u16
const I64: u8 = 11; // base, then a block of i32
// layouts
const PLANAR: u8 = 0;
const CFA: u8 = 1;
const INTERLEAVED: u8 = 2;
// coders
const FAST: u8 = 0;
const MAX: u8 = 1;
const FLOAT: u8 = 2;

const FAST_BAND: usize = 1024;

/// Integer value of a header card.
fn card_int(card: &[u8]) -> Option<i64> {
    if card.len() < 10 || card[8] != b'=' { return None; }
    let s = std::str::from_utf8(&card[10..]).ok()?;
    s.split('/').next()?.trim().parse::<i64>().ok()
}
pub struct Head { pub len: usize, pub bitpix: i64, pub dims: Vec<usize>, pub bayer: bool, image: bool, table: bool, data: usize }
/// Header at the start of `d`; None if it is not a well-formed header.
pub fn head(d: &[u8]) -> Option<Head> {
    if !(d.starts_with(b"SIMPLE  =") || d.starts_with(b"XTENSION=")) { return None; }
    let ext = d[0] == b'X';
    let (mut bitpix, mut naxis, mut dims) = (0i64, 0usize, [0usize; 1000]);
    let (mut pc, mut gc, mut bayer, mut groups) = (0usize, 1usize, false, false);
    let kind = d.get(10..80)?;
    for (i, c) in d.chunks_exact(80).enumerate() {
        let int = || card_int(c);
        let size = || int().and_then(|v| usize::try_from(v).ok());
        match &c[..8] {
            b"BITPIX  " => bitpix = int()?,
            b"NAXIS   " => naxis = size().filter(|&v| v < 1000)?,
            b"PCOUNT  " if ext => pc = size()?,
            b"GCOUNT  " if ext => gc = size()?,
            b"GROUPS  " => groups = c[10..].iter().find(|&&b| b != b' ') == Some(&b'T'),
            b"BAYERPAT" => bayer = true,
            b"END     " => {
                let len = (i + 36) / 36 * 2880;
                if len > d.len() || groups { return None; }
                let dims = dims[..naxis].to_vec();
                let n = if naxis == 0 { 0 } else { dims.iter().try_fold(1usize, |a, &b| a.checked_mul(b))? };
                let data = n.checked_add(pc)?.checked_mul(gc)?.checked_mul(bitpix.unsigned_abs() as usize / 8)?;
                let name = |s: &[u8]| ext && kind.starts_with(s);
                return Some(Head { len, bitpix, dims, bayer, image: n > 0 && pc == 0 && gc == 1 && (!ext || name(b"'IMAGE ")), table: name(b"'BINTABLE") || name(b"'TABLE "), data });
            }
            k if k.starts_with(b"NAXIS") => {
                if let Some(j) = std::str::from_utf8(&k[5..]).ok().and_then(|s| s.trim().parse::<usize>().ok()) { if (1..1000).contains(&j) { dims[j - 1] = size()?; } }
            }
            _ => {}
        }
    }
    None
}

fn shuffle(d: &[u8], n: usize) -> Vec<u8> {
    let m = d.len() / n; let mut o = Vec::with_capacity(d.len());
    for j in 0..n { o.extend((0..m).map(|i| d[i * n + j])); }
    o.extend_from_slice(&d[m * n..]); o
}
fn unshuffle(d: &[u8], n: usize) -> Vec<u8> {
    let m = d.len() / n; let mut o = vec![0u8; d.len()];
    for j in 0..n { for i in 0..m { o[i * n + j] = d[j * m + i]; } }
    o[m * n..].copy_from_slice(&d[m * n..]); o
}
fn bytes_block(d: &[u8], n: usize) -> Vec<u8> { let mut o = vec![BYTES]; wr32(&mut o, n as u32); o.extend_from_slice(&zl(&shuffle(d, n))); o }

/// Pixel order -> consecutive planes. Returns the geometry of the planes.
fn plane_dims(w: usize, h: usize, np: usize, l: u8) -> (usize, usize, usize) { match l { CFA => (w / 2, h / 2, 4 * np), INTERLEAVED => (h, np, w), _ => (w, h, np) } }
#[inline] fn place(i: usize, w: usize, h: usize, np: usize, l: u8) -> usize {
    match l {
        CFA => { let (f, r) = (i / (w * h), i % (w * h)); let (y, x) = (r / w, r % w); ((f * 4 + (y % 2) * 2 + x % 2) * (h / 2) + y / 2) * (w / 2) + x / 2 }
        INTERLEAVED => (i % w) * h * np + i / w,
        _ => i,
    }
}
fn arrange<T: Copy + Default>(v: Vec<T>, w: usize, h: usize, np: usize, l: u8) -> Vec<T> {
    if l == PLANAR { return v; }
    let mut o = vec![T::default(); v.len()]; for (i, &x) in v.iter().enumerate() { o[place(i, w, h, np, l)] = x; } o
}
fn restore<T: Copy>(v: Vec<T>, w: usize, h: usize, np: usize, l: u8) -> Vec<T> {
    if l == PLANAR { return v; }
    (0..v.len()).map(|i| v[place(i, w, h, np, l)]).collect()
}
/// Colour-filter mosaics are recognised from the data (many cameras do not write BAYERPAT): pixels two steps
/// apart are then more alike than direct neighbours. The keyword only lowers the bar.
fn mosaic(at: impl Fn(usize) -> f64, w: usize, h: usize, key: bool) -> bool {
    if w % 2 != 0 || h % 2 != 0 || w < 16 || h < 16 { return false; }
    let (mut a, mut b, mut s) = (Vec::new(), Vec::new(), 0x9E37_79B9_7F4A_7C15u64);
    for _ in 0..20_000 {
        s ^= s << 13; s ^= s >> 7; s ^= s << 17;
        let i = (2 + (s >> 8) as usize % (h - 2)) * w + 2 + (s >> 36) as usize % (w - 2);
        let v = at(i);
        let q = |d: f64| if d.is_finite() { d.abs() } else { 0.0 };
        a.push(q(v - at(i - 1)) + q(v - at(i - w))); b.push(q(v - at(i - 2)) + q(v - at(i - 2 * w)));
    }
    let med = |v: &mut Vec<f64>| { v.sort_unstable_by(f64::total_cmp); v[v.len() / 4..v.len() * 3 / 4].iter().sum::<f64>() };
    med(&mut b) < med(&mut a) * if key { 1.05 } else { 0.95 }
}

/// Sample as raw bits.
#[inline] fn bits(c: &[u8]) -> u64 { c.iter().fold(0, |a, &b| a << 8 | b as u64) }
fn is_float(bitpix: i64) -> bool { bitpix < 0 }
/// Codes the class map (0 = ordinary) pixel by pixel from the classes of six neighbours.
fn mask_run(m: &mut [u8], w: usize, mut code: impl FnMut(u32, &mut Bit) -> u32) {
    let mut t = vec![[Bit::new(); 4]; 4096];
    for i in 0..m.len() {
        let x = i % w; let at = |c: bool, o: usize| if c { m[i - o] as usize } else { 0 };
        let (up, up2) = (i >= w, i >= 2 * w);
        let c = &mut t[at(x > 0, 1) | at(up, w) << 2 | at(up && x + 1 < w, w - 1) << 4 | at(up && x > 0, w + 1) << 6 | at(x > 1, 2) << 8 | at(up2, 2 * w) << 10];
        let hi = code(m[i] as u32 >> 1, &mut c[1]); let lo = code(m[i] as u32 & 1, &mut c[2 + hi as usize]);
        m[i] = (hi << 1 | lo) as u8;
    }
}
fn put_mask(m: &mut [u8], w: usize) -> Vec<u8> { let mut e = rc::Enc::new(); mask_run(m, w, |b, p| { e.encode(b, p.p0()); p.upd_slow(b); b }); e.finish() }
fn get_mask(b: &[u8], n: usize, w: usize) -> Vec<u8> { let mut d = rc::Dec::new(b); let mut m = vec![0; n]; mask_run(&mut m, w, |_, p| { let b = d.decode(p.p0()); p.upd_slow(b); b }); m }
/// Bit patterns that repeat too often to belong to the noise: blanks (NaN, -0.0) and constant areas.
/// Returns (patterns, how many of them come first because they are not ordinary numbers).
fn special_values(px: &[u8], es: usize) -> (Vec<u64>, usize) {
    let n = px.len() / es; let st = (n / 65_536).max(1); let mut c: HashMap<u64, usize> = HashMap::new();
    for i in (0..n).step_by(st) { let i = (i + (i / st * 7919) % st).min(n - 1) * es; *c.entry(bits(&px[i..i + es])).or_default() += 1; }
    let k = n.div_ceil(st);
    let odd = |v: u64| { let x = if es == 4 { f32::from_bits(v as u32) as f64 } else { f64::from_bits(v) }; !x.is_finite() || x.to_bits() == 1 << 63 };
    let mut l: Vec<(bool, usize, u64)> = c.into_iter().map(|(v, c)| (!odd(v), k - c, v)).filter(|&(o, r, _)| (k - r) * if o { 100 } else { 1000 } > k).collect();
    l.sort_unstable(); l.truncate(3);
    (l.iter().map(|x| x.2).collect(), l.iter().filter(|x| !x.0).count())
}
fn fast_rows(h: usize) -> Vec<(usize, usize)> { let n = ((h + FAST_BAND / 2) / FAST_BAND).max(1); (0..n).map(|i| (h * i / n, h * (i + 1) / n)).collect() }
fn code_u16(v: &[u16], w: usize, h: usize, np: usize, coder: u8) -> Vec<u8> {
    let planes: Vec<&[u16]> = v.chunks_exact(w * h).collect();
    match coder {
        MAX => int16::encode(&planes, w, h),
        FAST => {
            let (mut o, mapped) = int16::remove_holes(&planes);
            let planes: Vec<&[u16]> = planes.iter().zip(&mapped).map(|(p, m)| m.as_deref().unwrap_or(p)).collect();
            let bs = fast_rows(h);
            let c = parallel(np * bs.len(), |j| { let (a, b) = bs[j % bs.len()]; let d = &planes[j / bs.len()][a * w..b * w]; encode_plane(d, w, b - a, *d.iter().max().unwrap() as u32) });
            for c in &c { put_blob(&mut o, c); }
            o
        }
        _ => float::encode(&v.iter().flat_map(|&x| (x as f32).to_be_bytes()).collect::<Vec<u8>>(), w, h, np, None),
    }
}
fn decode_u16(b: &[u8], w: usize, h: usize, np: usize, coder: u8) -> Res<Vec<u16>> {
    match coder {
        MAX => Ok(int16::decode(b, w, h, np)?.concat()),
        FAST => {
            let mut r = Reader::new(b); let holes = int16::read_holes(&mut r, np)?; let bs = fast_rows(h);
            let chunks = (0..np * bs.len()).map(|_| r.blob()).collect::<Res<Vec<_>>>()?;
            let parts = parallel(chunks.len(), |j| { let (a, b) = bs[j % bs.len()]; decode_plane(chunks[j], w, b - a) }).into_iter().collect::<Res<Vec<_>>>()?;
            Ok(parts.chunks(bs.len()).zip(&holes).flat_map(|(c, l)| int16::restore_holes(c.concat(), l)).collect())
        }
        FLOAT => Ok(floats(&float::decode(b, w, h, np, None)?, 4).iter().map(|&v| v as u16).collect()),
        _ => Err(Error::Unsupported),
    }
}
/// Lattice, layout and coder choice for u16 samples.
fn finish_u16(o: &mut Vec<u8>, v: Vec<u16>, w: usize, h: usize, np: usize, bayer: bool, level: Level) {
    let (g, c0) = find_lattice(&v);
    let k: Vec<u16> = v.iter().map(|&x| ((x as u32).saturating_sub(c0) / g) as u16).collect();
    let exc = pack_exceptions(&v, &k, g, c0); drop(v);
    let l = layout(|i| k[i] as f64, w, h, np, bayer);
    let k = arrange(k, w, h, np, l);
    let (pw, ph, pn) = plane_dims(w, h, np, l);
    let own = if level == Level::Max { MAX } else { FAST };
    let mut coder = own;
    if pn > 1 && l != CFA {
        // Planes of a cube or colour image may predict each other, which only the float coder exploits: try both on a central piece.
        let (r, m) = (ph.min(256), pn.min(4)); let y0 = (ph - r) / 2; let z0 = (pn - m) / 2;
        let s: Vec<u16> = (z0..z0 + m).flat_map(|z| k[(z * ph + y0) * pw..(z * ph + y0 + r) * pw].iter().copied()).collect();
        if code_u16(&s, pw, r, m, FLOAT).len() < code_u16(&s, pw, r, m, own).len() { coder = FLOAT; }
    }
    put_geometry(o, l, w, h, np);
    wr32(o, g); wr32(o, c0); put_blob(o, &exc);
    o.push(coder);
    o.extend_from_slice(&code_u16(&k, pw, ph, pn, coder));
}
fn layout(at: impl Fn(usize) -> f64, w: usize, h: usize, np: usize, bayer: bool) -> u8 {
    if (w == 3 || w == 4) && np > 4 && h > 4 { INTERLEAVED } else if np == 1 && mosaic(at, w, h, bayer) { CFA } else { PLANAR }
}
fn put_geometry(o: &mut Vec<u8>, l: u8, w: usize, h: usize, np: usize) { o.push(l); for v in [w, h, np] { wr32(o, v as u32); } }
struct Geometry { l: u8, w: usize, h: usize, np: usize }
/// Reads a geometry of at most `max` samples.
fn get_geometry(r: &mut Reader, max: usize) -> Res<Geometry> {
    let l = r.u8()?; let (w, h, np) = (r.u32()? as usize, r.u32()? as usize, r.u32()? as usize);
    volume(w, h, np, max)?;
    if l == CFA && (w % 2 != 0 || h % 2 != 0) { return Err(BAD); }
    let d = plane_dims(w, h, np, l); volume(d.0, d.1, d.2, max)?;
    if l > INTERLEAVED { return Err(Error::Unsupported); }
    Ok(Geometry { l, w, h, np })
}
fn read_u16(r: &mut Reader, max: usize) -> Res<Vec<u16>> {
    let Geometry { l, w, h, np } = get_geometry(r, max)?;
    let (g, c0) = (r.u32()?, r.u32()?); let exc = r.blob()?; let coder = r.u8()?;
    let (pw, ph, pn) = plane_dims(w, h, np, l);
    let mut k = restore(decode_u16(r.rest(), pw, ph, pn, coder)?, w, h, np, l);
    for v in &mut k { *v = (*v as u32).wrapping_mul(g).wrapping_add(c0) as u16; }
    apply_exceptions(&mut k, exc)?;
    Ok(k)
}
fn finish_f32(o: &mut Vec<u8>, v: Vec<f32>, w: usize, h: usize, np: usize, bayer: bool, mask: Option<&[u8]>) {
    let l = layout(|i| v[i] as f64, w, h, np, bayer);
    let (pw, ph, pn) = plane_dims(w, h, np, l);
    let px: Vec<u8> = arrange(v.iter().map(|x| x.to_bits()).collect(), w, h, np, l).iter().flat_map(|x: &u32| x.to_be_bytes()).collect(); drop(v);
    put_geometry(o, l, w, h, np);
    o.extend_from_slice(&float::encode(&px, pw, ph, pn, mask.map(|m| arrange(m.to_vec(), w, h, np, l)).as_deref()));
}
/// Samples as f32 bits; those hidden by the mask, which has one byte per sample, are 0.
fn read_f32(r: &mut Reader, mask: Option<&[u8]>, max: usize) -> Res<Vec<u32>> {
    let Geometry { l, w, h, np } = get_geometry(r, max)?; let (pw, ph, pn) = plane_dims(w, h, np, l);
    if mask.is_some_and(|m| m.len() != w * h * np) { return Err(BAD); }
    let mask = mask.map(|m| arrange(m.to_vec(), w, h, np, l));
    let d = float::decode(r.rest(), pw, ph, pn, mask.as_deref())?;
    Ok(restore(d.chunks_exact(4).map(|c| bits(c) as u32).collect(), w, h, np, l))
}

/// Finite values that are all multiples of 2^-e (e <= 8) within a 16-bit range: (e, base, samples).
fn scaled(v: &[f64]) -> Option<(u32, i64, Vec<u16>)> {
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for &x in v { if !(x.abs() < 1e9) || x.to_bits() == 1 << 63 || (x * 256.0).fract() != 0.0 { return None; } lo = lo.min(x); hi = hi.max(x); }
    let e = (0..=8).find(|&e| { let s = (1u32 << e) as f64; v.iter().all(|x| (x * s).fract() == 0.0) })?;
    let s = (1u32 << e) as f64; let base = (lo * s) as i64;
    if (hi * s) as i64 - base > 65535 { return None; }
    Some((e, base, v.iter().map(|x| ((x * s) as i64 - base) as u16).collect()))
}

fn image_dims(n: usize, dims: &[usize]) -> (usize, usize, usize) {
    let d: Vec<usize> = dims.iter().copied().filter(|&v| v > 1).collect();
    let mut w = d.first().copied().unwrap_or(1); let mut h = d.get(1).copied().unwrap_or(1); let mut np = n / w / h;
    if h == 1 { h = n.isqrt().clamp(1, 64); while n % h != 0 { h -= 1; } w = n / h; } // spectrum or time series
    else if w > 4 && np > 1 && w * h < 4096 { h *= np; np = 1; } // cubes of tiny planes: stack them
    (w, h, np)
}
fn encode_image(px: &[u8], bitpix: i64, dims: &[usize], bayer: bool, level: Level) -> Vec<u8> {
    let es = (bitpix.unsigned_abs() / 8) as usize; let n = px.len() / es;
    let (w, h, np) = image_dims(n, dims);
    if n < 256 || w.max(h) >= 1 << 31 { return bytes_block(px, es); }
    // Processed data can repeat exact values that a noise model cannot see: compare with zlib on 16 pieces spread evenly over the image
    // (not at its very ends: those are often blank and would make zlib look good).
    let cell = n / 16; let k = cell.min(1 << 16); let m = k * es;
    let (o, z) = std::thread::scope(|s| {
        let z = s.spawn(|| (0..16).map(|i| { let a = (cell * i + (cell - k) / 2) * es; zl(&shuffle(&px[a..a + m], es)).len() }).sum::<usize>());
        (if is_float(bitpix) { encode_float(px, bitpix, (w, h, np), bayer, level) } else { encode_pixels(px, bitpix, (w, h, np), bayer, level, None) }, z.join().unwrap())
    });
    if ((z as f64) / (16 * m) as f64) * 0.97 < o.len() as f64 / px.len() as f64 { let z = bytes_block(px, es); if z.len() < o.len() { return z; } }
    o
}
/// Splits off blanks and constant areas, then picks integers, palette or the float coder for the rest.
fn encode_float(px: &[u8], bitpix: i64, dim: (usize, usize, usize), bayer: bool, level: Level) -> Vec<u8> {
    let es = (bitpix.unsigned_abs() / 8) as usize; let w = dim.0;
    let (sp, blanks) = special_values(px, es);
    let wrap = |k: usize, f: &dyn Fn(&[u8], Option<&[u8]>) -> Option<Vec<u8>>| -> Option<Vec<u8>> {
        if k == 0 { return f(px, None); }
        let mut mask: Vec<u8> = px.chunks_exact(es).map(|c| { let v = bits(c); sp[..k].iter().position(|&s| s == v).map_or(0, |i| i as u8 + 1) }).collect();
        // Hidden samples take the previous ordinary value.
        let first = mask.iter().position(|&m| m == 0)?;
        let mut q = px.to_vec(); let mut last = first * es;
        for (i, &m) in mask.iter().enumerate() { if m == 0 { last = i * es; } else { q.copy_within(last..last + es, i * es); } }
        let inner = f(&q, Some(&mask))?; drop(q);
        let mut o = vec![MASKED, es as u8, k as u8];
        for v in &sp[..k] { o.extend_from_slice(&v.to_le_bytes()); }
        wr32(&mut o, w as u32); o.extend_from_slice(&(mask.len() as u64).to_le_bytes());
        put_blob(&mut o, &put_mask(&mut mask, w)); o.extend_from_slice(&inner);
        Some(o)
    };
    // Measurements stored as floats: integers first, they need no other mask than the blanks.
    if let Some(o) = wrap(blanks, &|q, _| encode_scaled(q, es, dim, bayer, level)) { return o; }
    let float = || wrap(sp.len(), &|q, m| Some(encode_pixels(q, bitpix, dim, bayer, level, m)));
    if let Some(pal) = wrap(blanks, &|q, _| encode_palette(q, es, dim, bayer, level)) {
        return float().filter(|f| f.len() < pal.len()).unwrap_or(pal);
    }
    float().unwrap_or_else(|| bytes_block(px, es))
}
fn floats(px: &[u8], es: usize) -> Vec<f64> { if es == 4 { px.chunks_exact(4).map(|c| f32::from_be_bytes(c.try_into().unwrap()) as f64).collect() } else { px.chunks_exact(8).map(|c| f64::from_be_bytes(c.try_into().unwrap())).collect() } }
fn encode_scaled(px: &[u8], es: usize, (w, h, np): (usize, usize, usize), bayer: bool, level: Level) -> Option<Vec<u8>> {
    let (e, base, k) = scaled(&floats(px, es))?;
    let mut o = vec![SCALED, es as u8, e as u8]; o.extend_from_slice(&base.to_le_bytes()); finish_u16(&mut o, k, w, h, np, bayer, level); Some(o)
}
/// Few distinct values (scaled counts, functions of counts): their ranks behave like integers.
fn encode_palette(px: &[u8], es: usize, (w, h, np): (usize, usize, usize), bayer: bool, level: Level) -> Option<Vec<u8>> {
    let n = px.len() / es; let max = 65_536.min(n / 16);
    let mut set = HashSet::new();
    for c in px.chunks_exact(es) { if set.insert(bits(c)) && set.len() > max { return None; } }
    let val = |v: u64| if es == 4 { f32::from_bits(v as u32) as f64 } else { f64::from_bits(v) };
    let mut t: Vec<u64> = set.into_iter().collect(); t.sort_unstable_by(|&a, &b| val(a).total_cmp(&val(b)).then(a.cmp(&b)));
    let rank: HashMap<u64, u16> = t.iter().enumerate().map(|(i, &v)| (v, i as u16)).collect();
    let k = px.chunks_exact(es).map(|c| rank[&bits(c)]).collect();
    let mut o = vec![PALETTE, es as u8];
    put_blob(&mut o, &zl(&shuffle(&t.iter().flat_map(|v| v.to_be_bytes()[8 - es..].to_vec()).collect::<Vec<u8>>(), es)));
    finish_u16(&mut o, k, w, h, np, bayer, level); Some(o)
}
fn encode_pixels(px: &[u8], bitpix: i64, (w, h, np): (usize, usize, usize), bayer: bool, level: Level, mask: Option<&[u8]>) -> Vec<u8> {
    let es = (bitpix.unsigned_abs() / 8) as usize; let n = px.len() / es;
    let mut o = Vec::new();
    match bitpix {
        16 => { o.push(I16); finish_u16(&mut o, px.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]]) ^ 0x8000).collect(), w, h, np, bayer, level); }
        8 => { o.push(U8); finish_u16(&mut o, px.iter().map(|&c| c as u16).collect(), w, h, np, bayer, level); }
        64 => {
            let v: Vec<i64> = px.chunks_exact(8).map(|c| i64::from_be_bytes(c.try_into().unwrap())).collect();
            let (lo, hi) = (*v.iter().min().unwrap(), *v.iter().max().unwrap());
            if hi as i128 - lo as i128 > u32::MAX as i128 { return bytes_block(px, es); }
            // keep values that already fit in an i32 as they are
            let base = if lo >= i32::MIN as i64 && hi <= i32::MAX as i64 { 0 } else { lo.wrapping_add(1 << 31) };
            o.push(I64); o.extend_from_slice(&base.to_le_bytes());
            o.extend_from_slice(&encode_pixels(&v.iter().flat_map(|&x| (x.wrapping_sub(base) as i32).to_be_bytes()).collect::<Vec<u8>>(), 32, (w, h, np), bayer, level, None));
        }
        32 => {
            let v: Vec<i32> = px.chunks_exact(4).map(|c| i32::from_be_bytes(c.try_into().unwrap())).collect();
            let mut q: Vec<i32> = v.iter().step_by((n / 100_000).max(1)).copied().collect(); q.sort_unstable();
            let (lo, hi) = (*v.iter().min().unwrap() as i64, *v.iter().max().unwrap() as i64);
            let base = if hi - lo < 65536 { lo } else { let (a, b) = (q[q.len() / 1000] as i64, q[q.len() - 1 - q.len() / 1000] as i64); (a - (b - a) / 4).max(lo) };
            let out = |s: u32| v.iter().filter(|&&x| !(0..65536i64 << s).contains(&(x as i64 - base))).count();
            let s = (0..=16).find(|&s| out(s) * 200 <= n).unwrap_or(16);
            if s > 0 && lo >= -(1 << 24) && hi <= 1 << 24 { o.push(I32_AS_F32); finish_f32(&mut o, v.iter().map(|&x| x as f32).collect(), w, h, np, bayer, mask); }
            else {
                let (mut bw, mut exc, mut last, mut k) = (BitWriter::default(), Vec::new(), 0, Vec::with_capacity(n));
                for (i, &x) in v.iter().enumerate() {
                    let t = x as i64 - base; let c = t.clamp(0, (65536i64 << s) - 1);
                    if c != t { put_varint(&mut exc, i - last); last = i; exc.extend_from_slice(&x.to_le_bytes()); }
                    k.push((c >> s) as u16); bw.put(c as u32 & ((1u32 << s) - 1), s);
                }
                o.push(I32); wr32(&mut o, base as i32 as u32); o.push(s as u8); put_blob(&mut o, &zl(&exc)); put_blob(&mut o, &bw.finish());
                finish_u16(&mut o, k, w, h, np, bayer, level);
            }
        }
        _ => {
            let v = floats(px, es);
            if es == 4 { drop(v); o.push(F32); finish_f32(&mut o, px.chunks_exact(4).map(|c| f32::from_be_bytes(c.try_into().unwrap())).collect(), w, h, np, bayer, mask); }
            else if v.iter().all(|&x| ((x as f32) as f64).to_bits() == x.to_bits()) { o.push(F64_AS_F32); finish_f32(&mut o, v.iter().map(|&x| x as f32).collect(), w, h, np, bayer, mask); }
            else {
                // Truncated f32 (exponent in the normal range, else 0 and a listed exception) and the remaining 29 bits.
                let (mut exc, mut last, mut f, mut lo) = (Vec::new(), 0, Vec::with_capacity(n), Vec::with_capacity(4 * n));
                for (i, x) in v.iter().enumerate() {
                    if mask.is_some_and(|m| m[i] != 0) { f.push(f.last().copied().unwrap_or(0.0)); continue; }
                    let t = f64::from_bits(x.to_bits() & !0x1FFF_FFFF) as f32; let r = (x.to_bits() & 0x1FFF_FFFF) as u32;
                    if (t as f64).to_bits() | r as u64 == x.to_bits() && t.is_finite() { f.push(t); lo.extend_from_slice(&r.to_be_bytes()); }
                    else { put_varint(&mut exc, i - last); last = i; exc.extend_from_slice(&x.to_le_bytes()); f.push(f.last().copied().unwrap_or(0.0)); lo.extend_from_slice(&[0; 4]); }
                }
                drop(v); o.push(F64_SPLIT); put_blob(&mut o, &zl(&exc)); put_blob(&mut o, &zl(&shuffle(&lo, 4)));
                finish_f32(&mut o, f, w, h, np, bayer, mask);
            }
        }
    }
    o
}
/// `max` bounds the number of samples of the block.
fn decode_block(b: &[u8], mask: Option<&[u8]>, max: usize) -> Res<Vec<u8>> {
    let mut r = Reader::new(b); let r = &mut r;
    let size = |r: &mut Reader| r.u8().and_then(|v| if v == 4 || v == 8 { Ok(v as usize) } else { Err(BAD) });
    Ok(match r.u8()? {
        MASKED if mask.is_none() => {
            let (es, k) = (size(r)?, r.u8()? as usize);
            if !(1..=3).contains(&k) { return Err(BAD); }
            let sp = (0..k).map(|_| r.u64()).collect::<Res<Vec<_>>>()?;
            let w = r.u32()? as usize; let n = usize::try_from(r.u64()?).map_err(|_| BAD)?;
            if w == 0 || n > max { return Err(BAD); }
            let m = get_mask(r.blob()?, n, w);
            if m.iter().any(|&c| c as usize > k) { return Err(BAD); }
            let mut o = decode_block(r.rest(), Some(&m), max)?;
            for (c, &m) in o.chunks_exact_mut(es).zip(&m) { if m != 0 { c.copy_from_slice(&sp[m as usize - 1].to_be_bytes()[8 - es..]); } }
            o
        }
        PALETTE => {
            let es = size(r)?; let t = unshuffle(&unzl(r.blob()?, 65536 * es)?, es);
            let mut o = Vec::new();
            for k in read_u16(r, max)? { o.extend_from_slice(t.get(k as usize * es..(k as usize + 1) * es).ok_or(BAD)?); }
            o
        }
        I64 => {
            let base = r.u64()? as i64;
            if !matches!(r.rest().first(), Some(&I32 | &I32_AS_F32)) { return Err(BAD); } // also prevents endless nesting
            decode_block(r.rest(), None, max)?.chunks_exact(4).flat_map(|c| (bits(c) as i32 as i64).wrapping_add(base).to_be_bytes()).collect()
        }
        BYTES => { let n = r.u32()? as usize; if n == 0 { return Err(BAD); } unshuffle(&unzl(r.rest(), max)?, n) }
        I16 => read_u16(r, max)?.iter().flat_map(|v| (v ^ 0x8000).to_be_bytes()).collect(),
        U8 => read_u16(r, max)?.iter().map(|&v| v as u8).collect(),
        I32 => {
            let base = r.u32()? as i32 as i64; let s = r.u8()? as u32;
            if s > 16 { return Err(BAD); }
            let exc = unzl(r.blob()?, max.saturating_mul(14))?; let mut lo = BitReader::new(r.blob()?);
            let mut v: Vec<i32> = read_u16(r, max)?.iter().map(|&k| (base + ((k as i64) << s) + lo.get(s) as i64) as i32).collect();
            let mut e = Reader::new(&exc); let mut i = 0usize;
            while !e.is_empty() { i = i.checked_add(e.varint()?).ok_or(BAD)?; *v.get_mut(i).ok_or(BAD)? = e.u32()? as i32; }
            v.iter().flat_map(|v| v.to_be_bytes()).collect()
        }
        SCALED => {
            let es = size(r)?; let e = r.u8()?; let base = r.u64()? as i64;
            if e > 8 { return Err(BAD); }
            let s = 1.0 / (1u32 << e) as f64;
            let v = read_u16(r, max)?; let f = v.iter().map(|&k| (k as i64).wrapping_add(base) as f64 * s);
            if es == 4 { f.flat_map(|x| (x as f32).to_be_bytes()).collect() } else { f.flat_map(|x| x.to_be_bytes()).collect() }
        }
        F32 => read_f32(r, mask, max)?.iter().flat_map(|v| v.to_be_bytes()).collect(),
        F64_AS_F32 => read_f32(r, mask, max)?.iter().flat_map(|&v| (f32::from_bits(v) as f64).to_be_bytes()).collect(),
        I32_AS_F32 => read_f32(r, mask, max)?.iter().flat_map(|&v| (f32::from_bits(v) as i32).to_be_bytes()).collect(),
        F64_SPLIT => {
            let exc = unzl(r.blob()?, max.saturating_mul(18))?; let lo = unshuffle(&unzl(r.blob()?, max.saturating_mul(4))?, 4);
            let f = read_f32(r, mask, max)?; let mut lo = Reader::new(&lo);
            let mut v = Vec::with_capacity(f.len());
            for (i, &f) in f.iter().enumerate() { v.push(if mask.is_some_and(|m| m[i] != 0) { 0 } else { (f32::from_bits(f) as f64).to_bits() | bits(lo.take(4)?) }); }
            let mut e = Reader::new(&exc); let mut i = 0usize;
            while !e.is_empty() { i = i.checked_add(e.varint()?).ok_or(BAD)?; *v.get_mut(i).ok_or(BAD)? = e.u64()?; }
            v.iter().flat_map(|v| v.to_be_bytes()).collect()
        }
        MASKED => return Err(BAD),
        _ => return Err(Error::Unsupported),
    })
}

/// None if the file does not start with a FITS header or has nothing for the special coders.
pub fn encode(file: &[u8], level: Level) -> Option<Vec<u8>> {
    let (mut p, mut done, mut other, mut blocks) = (0usize, 0usize, Vec::new(), Vec::new());
    while let Some(h) = file.get(p..).and_then(head) {
        let a = p + h.len; let Some(e) = a.checked_add(h.data).filter(|&e| e <= file.len()) else { break };
        let b = if h.image && matches!(h.bitpix, 8 | 16 | 32 | 64 | -32 | -64) { Some(encode_image(&file[a..e], h.bitpix, &h.dims, h.bayer, level)) }
            else if h.table && h.dims.len() == 2 && h.dims[0] > 0 && h.data >= 256 { Some(bytes_block(&file[a..e], h.dims[0])) } else { None };
        if let Some(b) = b.filter(|b| b.len() < h.data && b.len() < u32::MAX as usize) { other.extend_from_slice(&file[done..a]); blocks.push((a - done, b)); done = e; }
        p = e.div_ceil(2880) * 2880;
    }
    if blocks.is_empty() { return None; }
    other.extend_from_slice(&file[done..]);
    let mut o = Vec::new(); wr32(&mut o, blocks.len() as u32);
    for (gap, b) in &blocks { o.extend_from_slice(&(*gap as u64).to_le_bytes()); put_blob(&mut o, b); }
    o.extend_from_slice(&zl(&other));
    Some(o)
}
/// `max` is the length of the original file.
pub fn decode(b: &[u8], max: usize) -> Res<Vec<u8>> {
    let mut r = Reader::new(b);
    let n = r.u32()?;
    let l = (0..n).map(|_| Ok((r.u64()?, r.blob()?))).collect::<Res<Vec<_>>>()?;
    let other = unzl(r.rest(), max)?; let (mut q, mut o) = (Reader::new(&other), Vec::new());
    for (gap, c) in l {
        o.extend_from_slice(q.take(usize::try_from(gap).map_err(|_| BAD)?)?);
        o.extend_from_slice(&decode_block(c, None, max)?);
        if o.len() > max { return Err(BAD); }
    }
    o.extend_from_slice(q.rest());
    Ok(o)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{compress, decompress};
    fn rnd(n: usize) -> Vec<u32> { let mut s = 0x1234_5678_9ABC_DEFu64; (0..n).map(|_| { s ^= s << 13; s ^= s >> 7; s ^= s << 17; (s >> 16) as u32 }).collect() }
    fn hdu(first: bool, kind: &str, bitpix: i64, dims: &[usize], data: &[u8]) -> Vec<u8> {
        let mut t = format!("{:<80}", if first { "SIMPLE  =                    T".into() } else { format!("XTENSION= '{kind:<8}'") });
        let mut c = |k: &str, v: i64| t.push_str(&format!("{:<80}", format!("{k:<8}= {v:>20}")));
        c("BITPIX", bitpix); c("NAXIS", dims.len() as i64);
        for (i, &d) in dims.iter().enumerate() { c(&format!("NAXIS{}", i + 1), d as i64); }
        if !first { c("PCOUNT", 0); c("GCOUNT", 1); }
        t.push_str(&format!("{:<80}", "END"));
        let n = t.len().div_ceil(2880) * 2880; let mut o = format!("{t:<n$}").into_bytes();
        o.extend_from_slice(data); o.resize(o.len().div_ceil(2880) * 2880, 0); o
    }
    /// Round trip at both levels; returns the block types used at the fast level.
    fn rt(f: &[u8]) -> Vec<u8> {
        for l in [Level::Max, Level::Fast] { assert!(decompress(&compress(f, l)).unwrap() == f); }
        let Some(b) = encode(f, Level::Fast) else { return vec![] };
        let mut r = Reader::new(&b); let n = r.u32().unwrap(); (0..n).map(|_| { r.u64().unwrap(); r.blob().unwrap()[0] }).collect()
    }
    fn be<T, const N: usize>(v: impl Iterator<Item = T>, f: impl Fn(T) -> [u8; N]) -> Vec<u8> { v.flat_map(|x| f(x)).collect() }
    #[test] fn every_type_and_shape() {
        for dims in [vec![64, 40], vec![64, 40, 3], vec![3, 64, 40], vec![2560], vec![64, 40, 1, 1], vec![1, 64, 40], vec![8, 8, 40], vec![17, 23], vec![32, 20, 2, 2], vec![7], vec![1]] {
            let n: usize = dims.iter().product(); let r = rnd(n);
            let one = |bp, d: Vec<u8>| rt(&hdu(true, "", bp, &dims, &d));
            one(8, r.iter().map(|&x| x as u8 % 50).collect());
            one(16, be(r.iter(), |&x| (x as i16 % 100).to_be_bytes()));
            one(32, be(r.iter(), |&x| (x as i32 % 1000).to_be_bytes()));
            one(32, be(r.iter(), |&x| (x as i32).to_be_bytes()));
            one(-32, be(r.iter(), |&x| f32::from_bits(x).to_be_bytes()));
            one(-32, be(r.iter(), |&x| ((x % 999) as f32 * 0.25 - 7.0).to_be_bytes()));
            one(-64, be(r.iter(), |&x| (x as f64 * 1e-3).sqrt().to_be_bytes()));
            for o in [0i64, 1 << 40, i64::MIN] { one(64, be(r.iter(), |&x| (o + (x % 5000) as i64).to_be_bytes())); }
            one(64, be(r.iter(), |&x| ((x as i64) << 31).to_be_bytes()));
            for hole in [f64::NAN, 0.0, -0.0, 7.5] {
                let v = |i: usize, x: u32| if i % 64 < 20 || x % 11 == 0 { hole } else { (x as f64 + 1.0).sqrt() };
                one(-64, be(r.iter().enumerate(), |(i, &x)| v(i, x).to_be_bytes())); one(-32, be(r.iter().enumerate(), |(i, &x)| (v(i, x) as f32).to_be_bytes()));
            }
            one(-32, vec![0x7F; 4 * n]); one(-64, vec![0; 8 * n]);
            one(-64, be(r.iter(), |&x| f64::from_bits((x as u64) << 32 | (x ^ 0x55) as u64).to_be_bytes()));
        }
    }
    #[test] fn conversions_are_chosen_as_expected() {
        let r = rnd(40000); let d = [200usize, 200];
        let t = |bp, v: Vec<u8>| rt(&hdu(true, "", bp, &d, &v))[0];
        assert_eq!(t(32, be(r.iter().enumerate(), |(i, &x)| (if i % 999 == 0 { i32::MAX } else { i32::MIN + 100 + (x % 500) as i32 }).to_be_bytes())), I32);
        assert_eq!(t(32, be(r.iter(), |&x| ((x % 900_000) as i32).to_be_bytes())), I32_AS_F32);
        assert_eq!(t(-64, be(r.iter(), |&x| ((x % 3000) as f64).to_be_bytes())), SCALED);
        assert_eq!(t(-64, be(r.iter(), |&x| (((x % 90_000) as f32 + 9e5).sqrt() as f64).to_be_bytes())), F64_AS_F32);
        assert_eq!(t(-64, be(r.iter().enumerate(), |(i, &x)| (i as f64 / 7.0 + (x % 1000) as f64 / 999.0).to_be_bytes())), F64_SPLIT);
        assert_eq!(t(-32, be(r.iter(), |&x| (if x % 9 == 0 { -0.0 } else { (x % 30) as f32 }).to_be_bytes())), MASKED);
    }
    #[test] fn holes_cost_little() {
        // half of the image blank, with a slanted edge: about half the size of the full image
        let (w, h) = (300, 200); let r = rnd(w * h);
        let img = |hole: Option<f32>| hdu(true, "", -32, &[w, h], &be(r.iter().enumerate(), |(i, &x)| match hole { Some(v) if i % w < 100 + i / w / 2 => v, _ => ((x % 65_536) as f32 + 1e5).sqrt() }.to_be_bytes()));
        let full = compress(&img(None), Level::Fast).len();
        for v in [f32::NAN, 0.0, f32::from_bits(0xFFFF_FFFF)] { let f = img(Some(v)); assert_eq!(rt(&f), [MASKED]); let c = compress(&f, Level::Fast).len(); assert!(c < full * 56 / 100, "{c} {full}"); }
    }
    #[test] fn sampling_stays_inside_the_image() {
        for n in [65_535usize, 65_536, 131_071, 131_073, 199_999, 262_147, 720_000, 720_001] { assert_eq!(special_values(&vec![0u8; n * 4], 4).0, [0]); special_values(&vec![0u8; n * 8], 8); }
    }
    #[test] fn few_values_use_a_table() {
        let r = rnd(40_000); let t = |v: Vec<u8>| rt(&hdu(true, "", -64, &[200, 200], &v))[0];
        assert_eq!(t(be(r.iter().enumerate(), |(i, &x)| ((i / 300 + x as usize % 60) as f64 + 0.3).sqrt().to_be_bytes())), PALETTE);
    }
    #[test] fn extensions_tables_and_truncation() {
        let r = rnd(20000);
        let mut f = hdu(true, "", 8, &[], &[]);
        f.extend(hdu(false, "IMAGE", 16, &[200, 100], &be(r[..20000].iter(), |&x| (x as i16 % 77).to_be_bytes())));
        f.extend(hdu(false, "BINTABLE", 8, &[10, 200], &(0..2000).map(|i| if i % 10 == 9 { r[i] as u8 } else { (i % 10) as u8 }).collect::<Vec<_>>()));
        f.extend(hdu(false, "IMAGE", -32, &[100, 200], &be(r[..20000].iter(), |&x| (x as f32).sqrt().to_be_bytes())));
        assert_eq!(rt(&f), [I16, BYTES, F32]);
        f.extend_from_slice(b"trailing junk"); assert_eq!(rt(&f).len(), 3);
        for cut in [1, 13, 14, 3000, f.len() - 5000, f.len() - 2880 * 3] { rt(&f[..f.len() - cut]); }
    }
    #[test] fn undeclared_mosaic_is_split() {
        let (w, h) = (200, 120); let r = rnd(w * h);
        let v: Vec<u16> = (0..w * h).map(|i| [500u16, 900, 1000, 3000][(i / w % 2) * 2 + i % 2] + (r[i] % 32) as u16).collect();
        assert!(mosaic(|i| v[i] as f64, w, h, false)); assert!(!mosaic(|i| (r[i] % 32) as f64, w, h, false));
        for l in [PLANAR, CFA, INTERLEAVED] { let a: Vec<usize> = (0..4 * 6 * 10).collect(); assert!(restore(arrange(a.clone(), 4, 6, 10, l), 4, 6, 10, l) == a); }
        rt(&hdu(true, "", 16, &[w, h], &be(v.iter(), |x| x.to_be_bytes())));
    }
}
