//! Binary range coder (carry-propagating, 32-bit range, 16-bit probabilities) and the two-speed adaptive bit model.

pub struct Enc { low: u64, range: u32, cache: u8, cache_size: u64, out: Vec<u8> }
impl Enc {
    pub fn new() -> Self { Enc { low: 0, range: 0xFFFF_FFFF, cache: 0, cache_size: 1, out: Vec::new() } }
    fn shift_low(&mut self) {
        if (self.low as u32) < 0xFF00_0000 || (self.low >> 32) != 0 {
            let carry = (self.low >> 32) as u8;
            let mut temp = self.cache;
            loop {
                self.out.push(temp.wrapping_add(carry));
                temp = 0xFF;
                self.cache_size -= 1;
                if self.cache_size == 0 { break; }
            }
            self.cache = ((self.low >> 24) & 0xFF) as u8;
        }
        self.cache_size += 1;
        self.low = (self.low & 0x00FF_FFFF) << 8;
    }
    #[inline]
    pub fn encode(&mut self, bit: u32, p0: u32) {
        let bound = (self.range >> 16) * p0;
        if bit == 0 { self.range = bound; } else { self.low += bound as u64; self.range -= bound; }
        while self.range < (1 << 24) { self.range <<= 8; self.shift_low(); }
    }
    pub fn finish(mut self) -> Vec<u8> { for _ in 0..5 { self.shift_low(); } self.out }
}
pub struct Dec<'a> { buf: &'a [u8], pos: usize, range: u32, code: u32 }
impl<'a> Dec<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        let mut d = Dec { buf, pos: 1, range: 0xFFFF_FFFF, code: 0 };
        for _ in 0..4 { d.code = (d.code << 8) | d.next() as u32; }
        d
    }
    #[inline] fn next(&mut self) -> u8 { let b = if self.pos < self.buf.len() { self.buf[self.pos] } else { 0 }; self.pos += 1; b }
    #[inline]
    pub fn decode(&mut self, p0: u32) -> u32 {
        let bound = (self.range >> 16) * p0;
        let bit;
        if self.code < bound { self.range = bound; bit = 0; } else { self.code -= bound; self.range -= bound; bit = 1; }
        while self.range < (1 << 24) { self.range <<= 8; self.code = (self.code << 8) | self.next() as u32; }
        bit
    }
}

#[derive(Clone, Copy)]
pub struct Bit { a: u16, b: u16 }
impl Bit {
    pub fn new() -> Self { Bit { a: 32768, b: 32768 } }
    #[inline] pub fn p0(&self) -> u32 { ((self.a as u32 + self.b as u32) >> 1).clamp(64, 65535 - 64) }
    #[inline] pub fn upd(&mut self, bit: u32) {
        if bit == 0 { self.a += (65535 - self.a) >> 4; self.b += (65535 - self.b) >> 7; }
        else { self.a -= self.a >> 4; self.b -= self.b >> 7; }
    }
    /// Slower adaptation, used by the float coder.
    #[inline] pub fn upd_slow(&mut self, bit: u32) {
        if bit == 0 { self.a += (65535 - self.a) >> 5; self.b += (65535 - self.b) >> 8; }
        else { self.a -= self.a >> 5; self.b -= self.b >> 8; }
    }
}
