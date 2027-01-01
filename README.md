# fitszip

Lossless compressor for FITS files, written in Rust. It gives back exactly the original file, byte for byte. On public files from many instruments, its output is **10 to 17 % smaller than the best that fpack can do** with each image.

It works with files from any camera or telescope: raw frames, calibration frames, stacks, edited images, spectra, cubes and multi-extension files, with 8, 16, 32 and 64-bit integers and 32 and 64-bit floating-point numbers.

## Results

Compared with the smallest lossless output of the real `fpack` 1.7.0 for each file, among Rice, Hcompress and GZIP, by tiles and with the whole image as one tile (the default of fpack gives larger files):

| Public sample | Files | Best fpack | fitszip | fitszip `--max` | Files where fpack wins |
|---|---|---|---|---|---|
| 1, used for design | 41 | 249.3 MB | -10.5 % | -12.2 % | 0 |
| 2, used for design | 29 | 312.3 MB | -16.5 % | -17.1 % | 0 |
| 3, new instruments | 31 | 208.8 MB | -10.5 % | -12.3 % | 0 |

Sample 3 was chosen before measuring anything on it. The code as it was at that moment gave -10.2 % and -12.2 %, with one file larger than with fpack; a later change for speed removed that case. The gain depends on the data: from 1 to 5 % in the least favourable images to more than 50 % in some with blank areas or few distinct values. The median file is 8 to 9 % smaller.

The price is time. A raw frame of 20 megapixels takes 2.6 s to compress and 1.7 s to decompress on a computer with four threads; fpack needs 0.4 to 1.8 s, depending on the method. It is meant for storing and moving files, not for reading pieces of them: unlike fpack, a compressed file is not a FITS file, and has to be decompressed completely before use.

On images that are mostly exact repetitions, such as some processed maps or scans of photographic plates, general compressors like xz or bzip2 can do better.

On images that are mostly exact repetitions, such as some processed maps or scans of photographic plates, general compressors like xz or bzip2 can do better.

The measurements, including the failed experiments, are in [docs/LOG.md](docs/LOG.md) (in Spanish).

## Command line

```
cargo install --git https://github.com/daiangan/fitszip

fitszip c image.fits               # writes image.fits.fzip
fitszip c --max image.fits         # smaller, up to 3 times slower
fitszip d image.fits.fzip          # writes image.fits
fitszip v *.fzip                   # checks files without writing anything
```

Compressing always decompresses the result and compares it with the original before writing it. fitszip never deletes the original.

## Library

```rust
let packed = fitszip::compress(&file, fitszip::Level::Fast);
let file = fitszip::decompress(&packed)?;
```

- `decompress` returns the original or an error. Every file carries a CRC-32 and the SHA-256 of the original, and both are checked.
- Damaged or malicious data gives an error. `decompress_limited` also sets a maximum output size. There is no `unsafe` code in the crate.
- Everything is done in memory, with all processor cores.

## Format

The format is frozen since version 1.0 and described byte by byte in [docs/FORMAT.md](docs/FORMAT.md). A second decoder, [docs/reference_decoder.py](docs/reference_decoder.py), was written from that description alone and is tested against files written by releases 0.1 and 0.3 to 1.0. New versions will read all files of the earlier ones.

## How it works

1. **Find the real values.** Cameras often store 12 or 14-bit samples multiplied by 4 or 16, skip some codes, or save integers as floating-point numbers. These cases are detected and undone, exactly.
2. **Separate what does not mix.** The colours of a Bayer mosaic (detected from the data), blank areas and constant values are coded apart.
3. **Predict each pixel** from its neighbours with a filter fitted to each image, and to each colour plane.
4. **Code the error** with adaptive binary arithmetic coding, whose probabilities depend on the local noise and brightness. `--max` mixes four such models.

Most of a raw frame is noise, and noise cannot be compressed. That limit is close, so no lossless method will make these files much smaller.

## Tests

`cargo test --release` covers every data type, damaged and hostile input, and files written by earlier releases. `python tests/golden/check_reference.py` runs the second decoder.

## Licence

MIT. See [LICENSE](LICENSE).
