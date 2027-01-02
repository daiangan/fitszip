# fitszip

Lossless compressor for FITS files, written in Rust. It gives back exactly the original file, byte for byte. On public files from many instruments, its output is **10 to 17 % smaller than the best that fpack can do** with each image.

It works with files from any camera or telescope: raw frames, calibration frames, stacks, edited images, spectra, cubes and multi-extension files, with 8, 16, 32 and 64-bit integers and 32 and 64-bit floating-point numbers.

It is free for personal use, research and other noncommercial purposes. See the [licence](#licence).

## Install

**Ready-made program.** Download the file for your system from the [latest release](https://github.com/daiangan/fitszip/releases/latest) and unpack it. Nothing else is needed. In Windows it holds two programs: `fitszip-gui.exe`, with a window, and `fitszip.exe`, for the command line. In macOS and Linux, only the latter.

| System | File |
|---|---|
| Windows | [fitszip-windows-x64.zip](https://github.com/daiangan/fitszip/releases/latest/download/fitszip-windows-x64.zip) |
| macOS (Apple silicon and Intel) | [fitszip-macos-universal.tar.gz](https://github.com/daiangan/fitszip/releases/latest/download/fitszip-macos-universal.tar.gz) |
| Linux, x86-64 | [fitszip-linux-x64.tar.gz](https://github.com/daiangan/fitszip/releases/latest/download/fitszip-linux-x64.tar.gz) |
| Linux, ARM64 | [fitszip-linux-arm64.tar.gz](https://github.com/daiangan/fitszip/releases/latest/download/fitszip-linux-arm64.tar.gz) |

To use the command-line program, open a terminal in the folder where you unpacked it, and write `.\fitszip` (Windows) or `./fitszip` (macOS, Linux) instead of `fitszip` in the examples below, or put it in a folder of your `PATH`. The programs are not signed, so the system may warn about them. On macOS, `xattr -d com.apple.quarantine fitszip` removes the block. `SHA256SUMS`, in the same release, lets you check the download.

**With Rust.** If you have [Rust](https://rustup.rs) 1.88 or later, this builds and installs the program, ready to use from any folder:

```
cargo install --locked --git https://github.com/daiangan/fitszip
```

Either way, `fitszip --version` shows whether it works. Add `--features gui` to that command to install the program with a window too; it needs Rust 1.95, and has only been tested in Windows.

## Use, with a window

![The window of fitszip](docs/window.png)

1. Open `fitszip-gui.exe`. If Windows says that it protected your PC, it is because the program is not signed: choose *More info* and *Run anyway*.
2. Drop files or a folder on the window, or choose them with the buttons. FITS files go to *Compress* and `.fzip` files to *Decompress*; subfolders are included.
3. Choose where to save the results, and press the blue button.

- Every result is checked before it is saved. Your files are never deleted.
- If a result already exists, fitszip asks whether to skip it, save it with another name or replace it.
- A damaged file is marked in red, with the reason, and the rest go on.
- *Cancel* lets the current file finish.
- In another folder, the results keep the subfolders of the folder you added.

The window is in Spanish if Windows is, and in English otherwise. A FITS file that is itself compressed with gzip is kept as it is, unlike in the command line.

## Use, in the command line

```
fitszip c image.fits               # compress: writes image.fits.fzip
fitszip d image.fits.fzip          # decompress: writes image.fits
fitszip v image.fits.fzip          # check a file without writing anything
fitszip c --max image.fits         # smaller, up to 3 times slower
```

Compressing always decompresses the result and compares it with the original before writing it. fitszip never deletes the original, and does not overwrite a file unless you give its name as the output.

A whole folder, in Windows PowerShell:

```powershell
Get-ChildItem *.fits | ForEach-Object { fitszip c $_.FullName }      # compress
Get-ChildItem *.fzip | ForEach-Object { fitszip d $_.FullName }      # decompress
```

The same in macOS and Linux:

```sh
for f in *.fits; do fitszip c "$f"; done      # compress
for f in *.fzip; do fitszip d "$f"; done      # decompress
```

Use `*.fit` if your files end that way. Before deleting any original, check the compressed files. In macOS and Linux:

```sh
fitszip v *.fzip
```

In Windows PowerShell:

```powershell
fitszip v (Get-ChildItem *.fzip).FullName
```

**Without fitszip.** [docs/reference_decoder.py](docs/reference_decoder.py) decompresses with only Python and NumPy. It is a last resort: a frame of 12 megapixels takes about 3 minutes.

```
python reference_decoder.py image.fits.fzip image.fits
```

## Common problems

| Message | What to do |
|---|---|
| `command not found: fitszip`, or "not recognized" in Windows | After installing with Rust, open a new terminal; in macOS and Linux, `source ~/.cargo/env` also works. With the downloaded program, write `./fitszip` or `.\fitszip` in its folder |
| `linker 'cc' not found` when installing with Rust | The system's build tools are missing. macOS: `xcode-select --install`. Debian and Ubuntu: `sudo apt install build-essential` |
| `linker 'link.exe' not found` in Windows | Install the Visual Studio Build Tools with "Desktop development with C++", or use the downloaded program |
| An error about the version of Rust | `rustup update` |
| `already exists; give an output name to overwrite it` | fitszip does not overwrite by default. Move the existing file, or give another name: `fitszip d image.fits.fzip copy.fits` |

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

The measurements, including the failed experiments, are in [docs/LOG.md](docs/LOG.md) (in Spanish).

## Library

```toml
[dependencies]
fitszip = { git = "https://github.com/daiangan/fitszip", tag = "v1.2.0" }
```

```rust
let file = std::fs::read("image.fits")?;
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

`cargo test --release` covers every data type, damaged and hostile input, and files written by earlier releases. `python tests/golden/check_reference.py` runs the second decoder. `cargo test --release --features gui --bin fitszip-gui` tests what the window does with files.

## Paper and citation

The method, the measurements and the ideas that did not work are described in [the paper](https://doi.org/10.5281/zenodo.25897436), a preprint published on Zenodo. To cite fitszip:

> Gan, D. (2027). *fitszip: lossless compression of FITS images from any camera* (Version 1). Zenodo. https://doi.org/10.5281/zenodo.25897436

```bibtex
@misc{gan2027fitszip,
  author    = {Gan, Daian},
  title     = {fitszip: lossless compression of {FITS} images from any camera},
  year      = {2027},
  publisher = {Zenodo},
  version   = {1},
  doi       = {10.5281/zenodo.25897436},
  url       = {https://doi.org/10.5281/zenodo.25897436}
}
```

## Software that uses fitszip

- [Astro Archive](https://daiangan.github.io/astro-archive/en/) (Windows) packs finished folders into checked archives to free disk space, and can compress the FITS files inside with fitszip. By the same author, and used with the author's permission.

## Licence

fitszip is free for noncommercial use: personal use, research, teaching, and use by charities, public research organizations and governments, among others. The terms are those of the [PolyForm Noncommercial License 1.0.0](LICENSE), which is what counts; this is only a summary.

- **Commercial use**, such as including fitszip in a product that is sold, needs a separate permission. Write to the author, whose address is on the first page of [the paper](paper/fitszip.pdf).
- **The reference decoder**, [docs/reference_decoder.py](docs/reference_decoder.py), is under the MIT licence, so anyone, companies included, can always recover their files.
- **The paper**, in `paper/`, is under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).

The downloads include the licences of the libraries they contain, in `THIRD_PARTY_LICENSES.txt`.
