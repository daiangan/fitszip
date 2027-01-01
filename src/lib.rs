//! Lossless compression of FITS files.
//!
//! [`compress`] turns the bytes of a FITS file into a smaller, self-contained byte string, and [`decompress`] returns
//! exactly the original bytes, headers and padding included. Any other input is accepted too, but is only deflated.
//!
//! ```
//! # let file = b"SIMPLE  =                    T".to_vec();
//! let packed = fitszip::compress(&file, fitszip::Level::Fast);
//! assert_eq!(fitszip::decompress(&packed)?, file);
//! # Ok::<(), fitszip::Error>(())
//! ```
//!
//! Compressed data carries a CRC-32 and the SHA-256 of the original, and both are checked: `decompress` either returns the
//! original or an [`Error`]. The format is described in `docs/FORMAT.md`; files written by any release stay readable.
//!
//! Everything happens in memory, using all processor cores.
#![forbid(unsafe_code)]

mod io;
mod lattice;
mod legacy;
mod rc;
// Only the experiments of the repository look inside the coders.
#[cfg(feature = "internals")] #[doc(hidden)] pub mod fast;
#[cfg(feature = "internals")] #[doc(hidden)] pub mod float;
#[cfg(not(feature = "internals"))] mod fast;
#[cfg(not(feature = "internals"))] mod float;
mod hdu;
mod int16;

use io::{unzl, wr32, zl, Reader, Res};
use sha2::{Digest, Sha256};
use std::fmt;

/// Size against speed. [`decompress`] reads both.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Level {
    /// The default.
    #[default] Fast,
    /// Smaller integer images, up to 3 times slower in both directions. Floating-point data hardly changes.
    Max,
}

/// Why compressed data could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// The data does not start like a fitszip file.
    NotFitszip,
    /// Written by a newer release, with a feature this one does not know.
    Unsupported,
    /// Corrupted or truncated; the text says what was noticed first.
    Damaged(&'static str),
    /// The original is larger than the limit given to [`decompress_limited`].
    TooLarge { original: u64, limit: usize },
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotFitszip => f.write_str("not a fitszip file"),
            Error::Unsupported => f.write_str("written by a newer version of fitszip"),
            Error::Damaged(what) => write!(f, "damaged file: {what}"),
            Error::TooLarge { original, limit } => write!(f, "the original has {original} bytes, more than the limit of {limit}"),
        }
    }
}
impl std::error::Error for Error {}

/// What compressed data says about its original, without decoding it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Info {
    /// Length of the original in bytes.
    pub original_len: u64,
    /// SHA-256 of the original.
    pub sha256: [u8; 32],
}

/// Container: magic | mode | body | trailer. Trailer: SHA-256 of the original | its length, u64 | CRC-32 of all previous bytes.
/// The CRC rejects damaged files before any parsing; the SHA-256 proves that the output is the original.
/// The magic differs from the older ones in three bytes, so a damaged byte cannot turn a file into one without checksums.
const MAGIC: &[u8; 4] = b"FSQ3";
const MAGIC_V2: &[u8; 4] = b"FQ02"; // releases 0.2 and 0.3: no trailer
const MAGIC_V1: &[u8; 4] = b"FQ01"; // release 0.1: no trailer, no exception list
const TRAILER: usize = 32 + 8 + 4;
/// No coder can reach this ratio, so a larger declared length is a lie; it bounds what a tiny hostile file can allocate.
const MAX_RATIO: u64 = 200_000;

fn crc32(b: &[u8]) -> u32 { let mut c = flate2::Crc::new(); for p in b.chunks(1 << 30) { c.update(p); } c.sum() }
fn sha256(b: &[u8]) -> [u8; 32] { Sha256::digest(b).into() }
fn plausible(packed: usize) -> u64 { (packed as u64).saturating_mul(MAX_RATIO) }

/// Compresses a file held in memory. Never fails: what is not a FITS image is deflated.
pub fn compress(file: &[u8], level: Level) -> Vec<u8> {
    let (mut out, sha) = std::thread::scope(|s| {
        let h = s.spawn(|| sha256(file));
        let mut out = MAGIC.to_vec();
        match hdu::encode(file, level) { Some(b) => { out.push(4); out.extend_from_slice(&b); } None => { out.push(0); out.extend_from_slice(&zl(file)); } }
        (out, h.join().expect("hashing cannot fail"))
    });
    out.extend_from_slice(&sha);
    out.extend_from_slice(&(file.len() as u64).to_le_bytes());
    let c = crc32(&out);
    wr32(&mut out, c);
    out
}

/// Checks the CRC-32 and reads the trailer. Files of releases 0.1 to 0.3 have none: `Ok(None)`.
pub fn info(packed: &[u8]) -> Result<Option<Info>, Error> { Ok(open(packed)?.1) }

fn open(b: &[u8]) -> Res<(&[u8], Option<Info>)> {
    if b.starts_with(MAGIC_V1) || b.starts_with(MAGIC_V2) { return Ok((&b[4..], None)); }
    if !b.starts_with(MAGIC) { return Err(if b.starts_with(b"FSQ") { Error::Unsupported } else { Error::NotFitszip }); }
    if b.len() < 5 + TRAILER { return Err(Error::Damaged("truncated")); }
    let (head, crc) = b.split_at(b.len() - 4);
    if crc32(head).to_le_bytes() != crc { return Err(Error::Damaged("CRC-32 mismatch (corrupted or truncated)")); }
    let (body, t) = head.split_at(head.len() - 40);
    let mut r = Reader::new(t);
    let sha256 = r.take(32)?.try_into().expect("32 bytes were taken");
    Ok((&body[4..], Some(Info { original_len: r.u64()?, sha256 })))
}

/// Returns the original file, verified against its SHA-256.
pub fn decompress(packed: &[u8]) -> Result<Vec<u8>, Error> { decompress_limited(packed, isize::MAX as usize) }

/// Like [`decompress`], but refuses originals of more than `limit` bytes before allocating memory. Use it on untrusted data.
pub fn decompress_limited(packed: &[u8], limit: usize) -> Result<Vec<u8>, Error> {
    let (body, info) = open(packed)?;
    let Some(info) = info else {
        // No stored length: bound the output by what the input could possibly hold.
        return decode_body(body, packed.starts_with(MAGIC_V1), limit.min(usize::try_from(plausible(packed.len())).unwrap_or(limit)));
    };
    if info.original_len > limit as u64 { return Err(Error::TooLarge { original: info.original_len, limit }); }
    if info.original_len > plausible(packed.len()) { return Err(Error::Damaged("implausible length")); }
    let out = decode_body(body, false, info.original_len as usize)?;
    if out.len() as u64 != info.original_len || sha256(&out) != info.sha256 { return Err(Error::Damaged("SHA-256 mismatch: the decoded data is not the original")); }
    Ok(out)
}
/// `body` starts at the mode byte; no output or allocation unit may exceed `max` samples.
fn decode_body(body: &[u8], v1: bool, max: usize) -> Res<Vec<u8>> {
    let mut r = Reader::new(body);
    match r.u8()? {
        0 => unzl(r.rest(), max),
        m @ 1..=3 => legacy::decode(m, r.rest(), v1, max),
        4 => hdu::decode(r.rest(), max),
        _ => Err(Error::Unsupported),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn make(vals: &[u16], w: usize, h: usize, bayer: bool) -> Vec<u8> {
        let mut hd = String::new();
        let mut card = |s: String| hd.push_str(&format!("{s:<80}"));
        card("SIMPLE  =                    T".into());
        card("BITPIX  =                   16".into());
        card("NAXIS   =                    2".into());
        card(format!("NAXIS1  = {w:>20}"));
        card(format!("NAXIS2  = {h:>20}"));
        if bayer { card("BAYERPAT= 'RGGB    '".into()); }
        card("END".into());
        let mut f = format!("{hd:<2880}").into_bytes();
        for v in vals { f.extend_from_slice(&(v ^ 0x8000).to_be_bytes()); }
        while f.len() % 2880 != 0 { f.push(0); }
        f
    }
    fn noise(n: usize) -> Vec<u32> {
        let mut s = 0x1234_5678_9ABC_DEFu64;
        (0..n).map(|_| { s ^= s << 13; s ^= s >> 7; s ^= s << 17; (s >> 20) as u32 }).collect()
    }
    fn check(vals: &[u16], w: usize, h: usize, bayer: bool) -> usize {
        let f = make(vals, w, h, bayer);
        for l in [Level::Fast, Level::Max] { assert!(decompress(&compress(&f, l)).unwrap() == f); }
        let c = compress(&f, Level::Max);
        c.len()
    }
    #[test]
    fn lattice_with_exceptions() {
        let (w, h) = (200, 100);
        let r = noise(w * h);
        for (g, c) in [(4u32, 0u32), (16, 3), (10, 7), (1, 0)] {
            let clean: Vec<u16> = r.iter().map(|x| (c + g * (100 + x % 50)) as u16).collect();
            let mut dirty = clean.clone();
            // first and last pixel, extremes (below c, 65535), and one interior value
            dirty[0] = 0; dirty[1] = 65535; dirty[777] += 1; dirty[w * h - 1] = 1;
            assert_eq!(lattice::find_lattice(&dirty), (g, c));
            for b in [false, true] {
                let (a, d) = (check(&clean, w, h, b), check(&dirty, w, h, b));
                assert!(d < a + 400, "g={g}: {a} -> {d}");
            }
        }
    }
    #[test]
    fn degenerate_images() {
        check(&[65535; 64], 8, 8, true);
        check(&[0; 1], 1, 1, false);
        let r: Vec<u16> = noise(63 * 41).iter().map(|&x| x as u16).collect();
        check(&r, 63, 41, true);
    }
    fn sample() -> Vec<u8> { make(&noise(40 * 30).iter().map(|x| (x % 900 * 4) as u16).collect::<Vec<_>>(), 40, 30, true) }
    #[test]
    fn every_corruption_is_detected() {
        for f in [sample(), b"not a FITS file at all".to_vec(), Vec::new()] {
            for l in [Level::Fast, Level::Max] { assert!(decompress(&compress(&f, l)).unwrap() == f); }
            let c = compress(&f, Level::Max);
            for i in 0..c.len() {
                for bit in [1u8, 0x80] { let mut d = c.clone(); d[i] ^= bit; assert!(decompress(&d).is_err(), "byte {i}"); }
                assert!(decompress(&c[..i]).is_err(), "cut at {i}");
            }
            let mut d = c.clone(); d.push(0);
            assert!(decompress(&d).is_err());
        }
    }
    #[test]
    fn wrong_output_is_caught_even_with_valid_crc() {
        let mut c = compress(&sample(), Level::Fast);
        let n = c.len();
        c[n - 44] ^= 1; // stored SHA-256
        let crc = crc32(&c[..n - 4]).to_le_bytes();
        c[n - 4..].copy_from_slice(&crc);
        assert!(decompress(&c).unwrap_err().to_string().contains("SHA-256"));
    }
    #[test]
    fn fq02_files_are_still_readable() {
        let f = sample();
        let mut c = legacy::encode(&f, Level::Fast);
        c[..4].copy_from_slice(MAGIC_V2);
        assert!(info(&c).unwrap().is_none() && decompress(&c).unwrap() == f);
        assert!(decompress(&c[..60]).is_err());
    }
    #[test]
    fn v05_bodies_are_still_readable() {
        for bayer in [false, true] {
            let mut v: Vec<u16> = noise(90 * 60).iter().map(|x| (x % 900 * 4) as u16).collect(); v[50] += 1;
            let f = make(&v, 90, 60, bayer);
            for (l, m) in [(Level::Fast, 1), (Level::Max, 3)] { let b = legacy::encode(&f, l); assert!(b[4] == m && decode_body(&b[4..], false, f.len()).unwrap() == f); }
            let mut f = String::from_utf8(f[..2880].to_vec()).unwrap().replace("                  16", "                 -32").into_bytes();
            for x in noise(90 * 60) { f.extend_from_slice(&(x as f32).sqrt().to_be_bytes()); }
            let b = legacy::encode(&f, Level::Fast); assert!(b[4] == 2 && decode_body(&b[4..], false, f.len()).unwrap() == f);
            assert_eq!(compress(&f, Level::Fast)[4], 4);
        }
    }
    #[test]
    fn limits_and_foreign_data() {
        let f = sample(); let c = compress(&f, Level::Fast);
        assert_eq!(info(&c).unwrap().unwrap(), Info { original_len: f.len() as u64, sha256: sha256(&f) });
        assert_eq!(decompress_limited(&c, f.len()).unwrap(), f);
        assert_eq!(decompress_limited(&c, f.len() - 1), Err(Error::TooLarge { original: f.len() as u64, limit: f.len() - 1 }));
        assert_eq!(decompress(&f), Err(Error::NotFitszip)); assert_eq!(decompress(b""), Err(Error::NotFitszip));
        let mut c = c; c[3] = b'9'; assert_eq!(decompress(&c), Err(Error::Unsupported));
    }
    /// Hostile data with a valid CRC must give an error, never a panic: the body decoder is called directly.
    #[test]
    fn hostile_bodies_never_panic() {
        let r = noise(4000); let n = 40 * 30;
        let mut files = vec![make(&r[..n].iter().map(|x| if x % 200 == 0 { 7 } else { (x % 900 * 4) as u16 }).collect::<Vec<_>>(), 40, 30, true)];
        let real = |bp: i32, d: Vec<u8>| { let mut f = make(&[], 40, 30, false); let c = format!("{:<80}", format!("BITPIX  = {bp:>20}")); f[80..160].copy_from_slice(c.as_bytes()); f.extend(d); f };
        let v = |i: usize| if i % 40 < 9 { f64::NAN } else { (r[i] as f64 + 1.0).sqrt() };
        files.push(real(-32, (0..n).flat_map(|i| (v(i) as f32).to_be_bytes()).collect()));
        files.push(real(-64, (0..n).flat_map(|i| v(i).to_be_bytes()).collect()));
        files.push(real(-64, (0..n).flat_map(|i| ((r[i] % 30) as f64 + 0.3).sqrt().to_be_bytes()).collect()));
        files.push(real(-64, (0..n).flat_map(|i| ((r[i] % 30) as f64).to_be_bytes()).collect()));
        files.push(real(32, (0..n).flat_map(|i| ((r[i] % 900_000) as i32).to_be_bytes()).collect()));
        files.push(real(64, (0..n).flat_map(|i| ((r[i] % 5000) as i64 + (1 << 40)).to_be_bytes()).collect()));
        let mut bodies = Vec::new();
        for f in &files { for l in [Level::Fast, Level::Max] { let c = compress(f, l); assert_eq!(c[4], 4); bodies.push((c[4..c.len() - TRAILER].to_vec(), f.len())); } }
        for f in &files[..2] { for l in [Level::Fast, Level::Max] { bodies.push((legacy::encode(f, l)[4..].to_vec(), f.len())); } }
        let mut s = 99u64;
        let mut next = move |n: usize| { s ^= s << 13; s ^= s >> 7; s ^= s << 17; (s >> 11) as usize % n };
        for (b, len) in &bodies {
            for i in 0..1500 {
                let mut d = b.clone();
                // mostly the structured start, where sizes and types live
                for _ in 0..1 + i % 3 { let m = if i % 4 == 0 { d.len() } else { d.len().min(400) }; let p = next(m); d[p] = match next(4) { 0 => 0, 1 => 255, 2 => d[p] ^ (1 << next(8)), _ => next(256) as u8 }; }
                if i % 10 == 9 { let m = next(d.len()); d.truncate(m); }
                if let Ok(o) = decode_body(&d, i % 50 == 0, *len) { assert!(o.len() <= 40 * len, "{}", o.len()); }
            }
        }
    }
}
