# Changelog

## 1.2.0

- New licence: fitszip is free for noncommercial use, under the PolyForm Noncommercial License 1.0.0. Commercial use needs a permission from the author. Versions 1.0.0 and 1.1.0 remain under the MIT licence.
- The reference decoder in Python stays under the MIT licence: anyone, companies included, can always recover their files.
- The programs, the format and the sizes are those of 1.1.0.

## 1.1.0

- `fitszip-gui`, a program with a window for Windows: add files or a folder, compress or decompress them, with no terminal. In English and Spanish.
- The format, the sizes and the library are those of 1.0.0. Files of both versions are interchangeable.

## 1.0.0

First public release, under a new name: releases 0.1 to 0.7 were called fitsq. Output is the same as that of 0.7, byte for byte.

- The format is frozen and documented, with a second decoder written from the description.
- New library interface: `compress`, `decompress`, `decompress_limited`, `info`, `Level` and `Error`.
- Damaged or malicious files always give an error, and never use more memory than the original needs.
- Ready-made programs for Windows, macOS and Linux.
- The command line picks output names (`.fzip`) and does not overwrite files unless told to.

## Before 1.0

- 0.7: blank and constant areas, tables of values and 64-bit integers.
- 0.6: every FITS image type, dimension and extension; Bayer mosaics detected from the data.
- 0.5: the `--max` level.
- 0.4: checksums.
- 0.3: floating-point images.
- 0.2: images with a few values off the common multiple.
- 0.1: 16-bit images.
