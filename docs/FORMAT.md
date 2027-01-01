# The fitszip format, version 1.0

This document is enough to write a decoder without reading the source code. `docs/reference_decoder.py` is such a decoder; the test suite runs it against the files in `tests/golden/`.

**Stability.** Every future release of fitszip will read every file described here. A change that older releases cannot read gets a new mode, block type or magic, so they report "written by a newer version" instead of returning wrong data. The encoder may change at any time, because nothing below prescribes how an encoder makes its choices.

Recommended file extension: `.fzip`. The original name, dates and permissions are not stored.

## 1. Conventions

- Numbers in the compressed file are **little-endian**: `u8 u16 u32 u64`, two's complement `i32 i64`, IEEE 754 `f32 f64`. Samples in a FITS file are big-endian.
- `blob` is a `u32` length followed by that many bytes. `zlib(x)` is a zlib stream (RFC 1950) that inflates to `x`.
- `varint` is unsigned LEB128: seven bits per byte, least significant group first, high bit set on all bytes but the last.
- `>>` on signed values is an arithmetic shift. Integer divisions of non-negative values round down. `clamp(v, a, b)` limits v to [a, b].
- Floating-point steps use IEEE 754 arithmetic, round to nearest even, **in the stated precision and order, without fused multiply-add**. The result of every `+`, `-` and `*` is rounded to the stated type. Conversions from float to integer truncate towards zero, saturate at the limits of the type and turn NaN into 0.
- An image has `w` columns, `h` rows and `np` planes. Sample (x, y, z) is at `(z*h + y)*w + x`, as in FITS.

A decoder must check everything it reads. Sizes that exceed the original length of section 2 prove that the file is damaged.

## 2. Container

| Field | Type | Content |
|---|---|---|
| magic | 4 bytes | `FSQ3` |
| mode | u8 | 0 or 4; 1 to 3 appear only in files of releases before 1.0 (section 10) |
| body | | depends on the mode |
| sha256 | 32 bytes | SHA-256 of the original file |
| length | u64 | length of the original file |
| crc | u32 | CRC-32 (the one of zlib and PNG) of all previous bytes |

A decoder should check `crc` before anything else, and `length` and `sha256` at the end.

**Mode 0:** the body is `zlib(file)`.

**Mode 4:** the file is cut into blocks (data units of FITS HDUs) and the bytes between them:

```
u32 n
n times:  u64 gap | blob block
zlib(other)
```

The original is, for each block, the next `gap` bytes of `other` followed by the decoded block; then what is left of `other`. A decoder does not need to understand FITS headers.

## 3. Blocks

The first byte of a block is its type. `es` is an element size in bytes, 4 or 8. `I` stands for an integer image (section 4) and `F` for a float image (section 5); both extend to the end of the block.

| Type | Name | Rest of the block | Decoded samples |
|---|---|---|---|
| 0 | BYTES | u32 es (any size ≥ 1), zlib(s) | s unshuffled, see below |
| 1 | I16 | I | `k XOR 0x8000` as 16 bits |
| 2 | U8 | I | k as 8 bits |
| 3 | I32 | i32 base, u8 s (≤ 16), blob zlib(exceptions), blob low, I | `base + (k << s) + low bits` as 32 bits |
| 4 | SCALED | u8 es, u8 e (≤ 8), i64 base, I | float `(k + base) * 2^-e` |
| 5 | F32 | F | f32 |
| 6 | F64_AS_F32 | F | the f32 converted to f64 |
| 7 | F64_SPLIT | blob zlib(exceptions), blob zlib(shuffled low), F | see below |
| 8 | I32_AS_F32 | F | the f32 converted to i32 |
| 9 | MASKED | see section 6 | |
| 10 | PALETTE | u8 es, blob zlib(shuffled table), I | the k-th element of the table |
| 11 | I64 | i64 base, block of type 3 or 8 | i64 `base + v` (modulo 2^64) for each i32 v of the inner block |

Decoded samples are written big-endian, in image order.

**Shuffle.** `n` bytes seen as elements of `es` bytes: first byte 0 of every element, then byte 1 of every element, and so on. The `n mod es` bytes that do not fill an element stay at the end. Binary tables are BYTES blocks whose element is a whole row.

**Exceptions.** A list, until the data ends, of `varint d | value`. Positions start at 0 and each entry adds its `d`. The value replaces the sample at that position: i32 in type 3, the 64 bits of the sample (u64) in type 7.

**I32.** `low` is a bit stream (section 7.3) with `s` bits per sample, in image order.

**F64_SPLIT.** Each f32 is converted to f64 and its bits are ORed with the next big-endian u32 of `low` (29 bits are used). Samples hidden by a mask have no entry in `low`.

**PALETTE.** The table, after unshuffling, holds big-endian samples of `es` bytes.

## 4. Integer images (`I`)

```
u8 layout | u32 w | u32 h | u32 np | u32 g | u32 c | blob exceptions | u8 coder | coder data
```

The coder yields 16-bit values `q` as `P` planes of `W` x `H`, which the layout puts in image order:

| Layout | W, H, P | Position in the planes of sample (x, y, z) |
|---|---|---|
| 0 PLANAR | w, h, np | the same |
| 1 CFA (w and h even) | w/2, h/2, 4 np | plane `4z + 2(y mod 2) + x mod 2`, row y/2, column x/2 |
| 2 INTERLEAVED | h, np, w | plane x, row z, column y |

Then `k = (q*g + c) mod 2^16`. `exceptions` is empty, or `zlib` of a list of `varint d | u16 v` with positions as in section 3; v is *added* to the sample modulo 2^16.

| Coder | Coder data |
|---|---|
| 0 FAST | holes, then one blob per plane and band (plane by plane), section 8; bands of B = 1024 |
| 1 MAX | holes, then one u32 length per plane and band, then the pieces themselves in the same order, section 9; bands of B = 512 |
| 2 FLOAT | section 5.1 on the values converted to f32; truncate the result to u16 |

**Bands.** H rows are cut into `n = max(1, (H + B/2) / B)` bands; band i has the rows from `H*i/n` to `H*(i+1)/n`, the last one excluded. Bands are independent, so they can be decoded in parallel. FAST and MAX start afresh in every plane and band.

**Holes.** A blob with the zlib stream of, for each plane: u32 count, then the ascending list of codes that never occur. Each code is stored as the distance to the previous one (the first, to 0) in bytes: 255 means "add 255 and read on". The coders work on the codes that remain, renumbered 0, 1, 2... in ascending order; the decoder maps them back.

## 5. Float images (`F`)

```
u8 layout | u32 w | u32 h | u32 np | float coder data
```

Layouts as in section 4.

### 5.1 Float coder data

```
u8 e (≤ 149) | blob zlib(exceptions) | u64 length of each band | bands
```

Bands of B = 512 rows. Exceptions are `varint d | 4 bytes`: positions in the order of the planes, and the final big-endian sample, which replaces the decoded one. They hold the values that the coder cannot represent: NaN, infinities and -0.0.

A band holds its piece of every plane, one after another:

```
u8 nc | (25 + 9 nc) x f64 weights | 7 x f32 thresholds | blob range-coded bits | blob raw bits
```

`nc` is the number of earlier planes used for prediction: at most 2, and at most the number of planes already decoded in the band. They are the last `min(2, number)` decoded ones, oldest first, of which the first `nc` are used.

**Map between floats and integers.** With `T = (151 - e) << 23`, and m the bits of |x|: `a = m < T ? trunc(f64(|x|) * 2^e + 0.5) : (m - T) + 2^24`, and `fwd(x) = a`, or `-a` if the sign bit of x is set. The inverse, for a = |v|: if `a < 2^24`, `f32(a * 2^-e)`; otherwise the float with bits `(a - 2^24 + T) mod 2^32`; negated if v < 0.

**Padding.** The plane is surrounded by 3 columns on each side and 3 rows above, initially 0. Before a row y > 0 starts, its 3 left cells get the value of the first pixel of row y-1. When a row is complete, its 3 right cells get the value of its last pixel. Row -1 and the rows above stay 0.
A finished plane that serves as reference is padded anew: left and right cells get the first and last pixel of their own row, and the rows above the first and below the last (one each) are copies of them, corners included.

**Prediction p** (f32). In the first 3 rows of a band: the pixel to the left; for x = 0, the pixel above; for the first pixel, 0. Otherwise a sum in f64: `s = bias + D(own)`, then `s = s + D(r)` for each reference plane r in order, and `p = f32(clamp(s, -FLT_MAX, FLT_MAX))`. `bias` is the last weight.

`D` is a dot product in f64 of weights and neighbours. Four partial sums start at 0. Neighbours are taken in groups of four, and within a group the j-th product is added to the j-th partial sum. The result is `(s0 + s1) + (s2 + s3)`, to which the products left over when the number is not a multiple of 4 are added one by one.

- Own plane, weights 0 to 23: (dy, dx) for dy = -3, -2, -1 and, in each, dx = -3 to 3; then (0, -3), (0, -2), (0, -1).
- Each reference plane, the next 9 weights: dy = -1, 0, 1 and, in each, dx = -1, 0, 1.

**Contexts.** R(y, x) is |residual| limited to 2^32 - 1. Cells outside: R is 0 above the band; the two cells to the left of row y hold R(y-1, 0), and the two to the right of a complete row hold its last value.

```
E   = 2 (R(y,x-1) + R(y-1,x)) + R(y,x-2) + R(y-1,x-1) + R(y-1,x+1) + R(y-2,x)
lg  = min(LG(E), 143)
lev = number of thresholds t with p >= t
sc  = 3 S(left) + S(above),  S(v) = 0 if v < p, 1 if v = p, 2 if v > p
```

`LG(v)` is v for v < 4; otherwise, with `b = floor(log2 v)`, `4 (b - 1) + ((v >> (b - 2)) & 3)`. `left` and `above` are the cells of the padded plane.

**Residual r.** All models are fresh (section 7.2) for each plane of each band and use the *slow* rates. Coded bits:

1. `k`, the number of bits of |r| (0 to 63), as 6 bits from the highest down. The model of each is selected by (lg, lev, node); node starts at 1 and becomes `2 node + bit`.
2. If k > 0, the k - 1 bits of |r| after the leading one, from the highest down. The first two are modelled by (lg, k, node), node as before. The rest are raw bits (section 7.3), in groups of 24 and a last group of what is left; within |r| the groups go from high to low.
3. If k > 0, the sign (1 = negative), modelled by sc.

The sample is `inverse(fwd(p) + r)`. Its value, or 0 if it is not finite, goes to the padded plane.

**With a mask** (section 6), hidden pixels have no coded bits. Their decoded value is arbitrary, but they still take part in the predictions of their neighbours. In the padded plane they get the cell above, if y > 0 and (x = 0 or the pixel above is not hidden); otherwise the cell to the left, if x > 0; otherwise 0. Their R is `(R(y,x-1) + R(y-1,x)) / 2`.

## 6. Masked images

```
u8 es | u8 n (1 to 3) | n x u64 values | u32 w | u64 samples | blob mask | inner block
```

The mask gives each sample a class from 0 to n. Class 0 comes from the inner block. Class c > 0 is a sample whose big-endian bytes are the low `es` bytes of value c. If the inner block contains a float image (types 5, 6, 7), its coder skips the hidden samples as described in section 5; the mask is rearranged by the same layout as the samples. Other inner blocks code all samples and the hidden ones are overwritten. A masked block does not contain another one.

Classes are range-coded in image order, all planes as one image of width w. Each takes two bits, `hi` and `lo`, of `2 hi + lo`. Their models have *slow* rates and are selected by a 12-bit context and a node, which is 1 for `hi` and `2 + hi` for `lo`. With m(dx, dy) the class of a neighbour, 0 if it is outside the image:

```
context = m(-1,0) + 4 m(0,-1) + 16 m(1,-1) + 64 m(-1,-1) + 256 m(-2,0) + 1024 m(0,-2)
```

## 7. Entropy coding

### 7.1 Range coder

The state is two u32, `range` and `code`. Bytes beyond the end of the data read as 0.

```
init:       skip one byte; range = 0xFFFFFFFF; code = the next four bytes, the first is the highest
decode(p0): bound = (range >> 16) * p0
            if code < bound:  bit = 0, range = bound
            else:             bit = 1, code -= bound, range -= bound
            while range < 2^24:  range <<= 8; code = (code << 8) | next byte
```

`p0` is the probability of a 0 in units of 1/65536.

### 7.2 Adaptive bit models

A model has two u16, a and b, both 32768 at the start. `p0 = clamp((a + b) >> 1, 64, 65471)`. After a 0, `a += (65535 - a) >> i` and `b += (65535 - b) >> j`; after a 1, `a -= a >> i` and `b -= b >> j`. *Fast* rates: i = 4, j = 7. *Slow* rates: i = 5, j = 8.

### 7.3 Bit streams

Values of n bits are packed from the least significant bit of each byte upwards, lowest bit of the value first. Bits beyond the end read as 0.

## 8. FAST coder

One plane of one band, W x H:

```
u32 W | u32 H | u32 vmax (≤ 65535) | 13 x i32 weights | 15 x u32 T | 7 x u32 Q | blob range-coded bits
```

**Prediction**: `p = clamp((weight[12] + sum of weight[i] * neighbour[i] + 32768) >> 16, 0, vmax)`, with a sum of 64 bits. Neighbours (dy, dx): (0,-1) (0,-2) (0,-3) (-1,-2) (-1,-1) (-1,0) (-1,1) (-1,2) (-2,-1) (-2,0) (-2,1) (-3,0). Rows above the first are replaced by the first, and columns outside by the nearest. If the result is a pixel not yet decoded, the pixel to the left is used, or 0 if x = 0.

**Contexts**: `A` is |residual| limited to 65535, 0 outside. `e = A(W) + A(N) + A(NW) + A(NE)`. `ctx = 8 * #(t in T: p >= t) + #(t in Q: e >= t)`. `sc = 3 S(W) + S(N)` with S as in section 5, and S = 1 for a neighbour outside.

**Residual r**, models with *fast* rates:

1. `k`, the number of bits of |r|, in unary: a 1 for each unit and a final 0, which is omitted when k = 16. Model (ctx, number of ones so far).
2. If k > 0, the k - 1 bits after the leading one, from the highest down. The first is modelled by (ctx, k, 0), the second by (ctx, k, 1 + first bit); the rest are decoded with p0 = 32768.
3. If k > 0, the sign (1 = negative), model (sc, min(k, 4)).

The sample is `(p + r) mod 2^16`.

## 9. MAX coder

One plane of one band, W x H:

```
45 x f32 weights | 23 x u16 T | blob range-coded bits | raw bits (section 7.3) to the end
```

**Neighbours**, in the order of the weights: dy = -5 to 0 and, in each, dx = -5 to 5, keeping those with `dy² + dx² <= 26` and (dy < 0 or dx < 0). There are 44; the last weight is the bias.

**Padding**: 5 rows above and 8 columns on each side, initially 0, filled as in section 5 (left cells from the first pixel of the previous row, before the row; right cells from the last pixel, after the row).

**Prediction mu** (f32). In the first 5 rows of a band, as in section 5 for its first 3. Otherwise, with all arithmetic in f32: four partial sums a0 to a3 start at 0. For each row dy = -5 to -1, a run of 12 cells from dx = -5 to 6; then, in the current row, a run of 8 cells from dx = -8 to -1. In each run, the i-th cell times its weight (0 if it is not a neighbour) is added to a[i mod 4]. `mu = bias + ((a0 + a1) + (a2 + a3))`.

`q = trunc(clamp(mu, 0, 65535) * 64 + 0.5)` in f32, `base = q >> 6`, `fr = (q >> 4) & 3`.

**Contexts.** R is `|64 x - q|` for a decoded pixel x. It is 0 above the band; the three cells to the left of a row y hold R(y-1, 0), and the three to the right of a complete row hold its last value. For the first row, all are 0.

```
near = 2 (R(y,x-1) + R(y-1,x)) + R(y,x-2) + R(y-1,x-1) + R(y-1,x+1) + R(y-2,x)
wide = sum of R over the rows y-1, y-2, y-3 and the columns x-3 to x+3, plus R(y,x-3) + R(y,x-2) + R(y,x-1)
l    = number of T with T <= base
c0 = 4 min(LG(near), 127) + fr        c1 = l
c2 = 4 min(LG(wide), 127) + fr        c3 = 43 (l / 3) + min(LG(wide) / 3, 42)
```

`wide` is a sum modulo 2^32.

**Value x**, as a sequence of mixed bits (below), each with a node:

1. Node 0: `up`, 1 if x > base. Then `d = up ? x - base : base - x + 1`, which is at least 1.
2. With `o = up ? 1 : 66`, and k the number of bits of d after its leading one: k in unary, a 1 for each unit and a final 0, omitted when k = 16. Nodes `o + (number of ones so far)`.
3. The k bits of d after the leading one, from the highest down. The first two are mixed bits: node `o + 17 + 3(k - 1)` for the first, and that plus `1 + first bit` for the second. The rest are one raw value of k - 2 bits.

**Mixed bits.** There are four tables of counters, selected by c0 to c3, with a counter per node (131 nodes), and a set of four f32 weights per node, shared by all contexts. A counter has a 22-bit probability of a 1, initially 2^21, and a count n, initially 0. Mixing weights start at 0.25.

```
x[i] = STRETCH[prob[i] >> 10]
s    = ((w[0] x[0] + w[1] x[1]) + w[2] x[2]) + w[3] x[3]         (f32; the sum starts at 0)
u    = (clamp(s, -11.9, 11.9) + 12) * 64,  j = trunc(u),  f = u - j
p    = SQUASH[j] + (SQUASH[j+1] - SQUASH[j]) * f
P1   = clamp(trunc(p * 65536), 24, 65512)
bit  = decode(65536 - P1)
err  = (bit ? 1 - p : -p) * 0.0007
w[i] = w[i] + err * x[i]
prob[i] += (((bit ? 65535 : 0) - (prob[i] >> 6)) * RATE[n[i]]) >> 9
n[i] = min(n[i] + 1, 999)
```

**Tables**, computed in f64 and rounded to f32:

- `exp(x)`: y = x / 1024; s = t = 1; for i = 1 to 11: t = t * y / i, s = s + t; then square s ten times.
- `sq(x) = 1 / (1 + exp(-x))`.
- `SQUASH[i] = sq((i - 768) / 64)` for i = 0 to 1537.
- `STRETCH[i]`, i = 0 to 4095: a = -12, b = 12; 40 times: m = (a + b) * 0.5, and if sq(m) < (i + 0.5) / 4096 then a = m, else b = m. The result is (a + b) * 0.5.
- `RATE[n] = max(327680 / (10 n + 16), 32)`, integer division.

The SHA-256 of STRETCH, SQUASH (f32) and RATE[0..1023] (i32), in that order and little-endian, starts with `8a85ca01947acf61`.

## 10. Older files

Releases 0.1 to 0.7 were called fitsq. Those from 0.4 on use the container of section 2. Before that, the magic is `FQ02` (0.2 and 0.3) or `FQ01` (0.1) and there is **no trailer**, so their integrity cannot be verified. Releases 0.6 and 0.7 wrote mode 4. The older modes hold one image in the primary HDU:

**Modes 1 and 3**, 16-bit images:

```
u32 (ignored) | blob zlib(header) | blob zlib(tail) | u32 w | u32 h | u8 np | u32 g | u32 c | blob exceptions | data
```

`FQ01` files lack the `exceptions` field. np is 1, or 4 for the CFA layout. In mode 1, data is one blob per plane, each a FAST piece (section 8) without holes or bands. In mode 3, it is the data of the MAX coder of section 4. Samples are `k XOR 0x8000`, big-endian.

**Mode 2**, f32 images: `blob zlib(header) | blob zlib(tail) | u32 w | u32 h | u32 np | float coder data` (section 5.1).

The original is header, samples, tail.
