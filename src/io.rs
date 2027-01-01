//! Checked reading of compressed data, zlib helpers and little-endian writing.
use crate::Error;
use flate2::{read::ZlibDecoder, write::ZlibEncoder, Compression};
use std::io::{Read, Write};

pub type Res<T> = Result<T, Error>;
pub const BAD: Error = Error::Damaged("invalid data");

/// Cursor over untrusted bytes: every read is bounds-checked.
pub struct Reader<'a> { b: &'a [u8] }
impl<'a> Reader<'a> {
    pub fn new(b: &'a [u8]) -> Self { Reader { b } }
    pub fn is_empty(&self) -> bool { self.b.is_empty() }
    pub fn rest(&self) -> &'a [u8] { self.b }
    pub fn take(&mut self, n: usize) -> Res<&'a [u8]> {
        if n > self.b.len() { return Err(Error::Damaged("unexpected end of data")); }
        let (a, b) = self.b.split_at(n); self.b = b; Ok(a)
    }
    fn array<const N: usize>(&mut self) -> Res<[u8; N]> { Ok(self.take(N)?.try_into().expect("N bytes were taken")) }
    pub fn u8(&mut self) -> Res<u8> { Ok(self.array::<1>()?[0]) }
    pub fn u16(&mut self) -> Res<u16> { self.array().map(u16::from_le_bytes) }
    pub fn u32(&mut self) -> Res<u32> { self.array().map(u32::from_le_bytes) }
    pub fn u64(&mut self) -> Res<u64> { self.array().map(u64::from_le_bytes) }
    pub fn f32(&mut self) -> Res<f32> { self.array().map(f32::from_le_bytes) }
    pub fn f64(&mut self) -> Res<f64> { self.array().map(f64::from_le_bytes) }
    /// u32 length, then that many bytes.
    pub fn blob(&mut self) -> Res<&'a [u8]> { let n = self.u32()? as usize; self.take(n) }
    /// LEB128.
    pub fn varint(&mut self) -> Res<usize> {
        let mut d = 0u64;
        for s in (0..63).step_by(7) { let c = self.u8()?; d |= ((c & 127) as u64) << s; if c < 128 { return usize::try_from(d).map_err(|_| BAD); } }
        Err(BAD)
    }
}
pub fn wr32(o: &mut Vec<u8>, v: u32) { o.extend_from_slice(&v.to_le_bytes()); }
pub fn put_varint(o: &mut Vec<u8>, mut d: usize) { while d >= 128 { o.push(d as u8 | 128); d >>= 7; } o.push(d as u8); }
pub fn put_blob(o: &mut Vec<u8>, b: &[u8]) { wr32(o, b.len() as u32); o.extend_from_slice(b); }

pub fn zl(data: &[u8]) -> Vec<u8> {
    let mut e = ZlibEncoder::new(Vec::new(), Compression::best());
    e.write_all(data).and_then(|()| e.finish()).expect("writing to memory cannot fail")
}
/// Inflates at most `max` bytes; more than that is an error.
pub fn unzl(data: &[u8], max: usize) -> Res<Vec<u8>> {
    let mut o = Vec::new();
    ZlibDecoder::new(data).take((max as u64).saturating_add(1)).read_to_end(&mut o).map_err(|_| Error::Damaged("invalid zlib stream"))?;
    if o.len() > max { return Err(BAD); }
    Ok(o)
}
/// Number of samples of a declared geometry, which must fit in `max`.
pub fn volume(w: usize, h: usize, np: usize, max: usize) -> Res<usize> {
    if w >= 1 << 31 || h >= 1 << 31 { return Err(BAD); }
    w.checked_mul(h).and_then(|v| v.checked_mul(np)).filter(|&v| v > 0 && v <= max).ok_or(BAD)
}
