//! Files written by every release must stay readable. See tests/golden/make.py.
use std::{collections::HashMap, fs, path::Path};

#[test]
fn files_of_every_release_are_readable() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let sums = fs::read_to_string(dir.join("SHA256SUMS")).unwrap();
    let sums: HashMap<&str, &str> = sums.lines().map(|l| l.split_once("  ").unwrap()).map(|(h, n)| (n.trim(), h)).collect();
    let mut n = 0;
    for f in fs::read_dir(&dir).unwrap().map(|f| f.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "fzip")) {
        let data = fitszip::decompress(&fs::read(&f).unwrap()).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
        // v1.0_max_mono16 -> mono16
        let name = f.file_stem().unwrap().to_str().unwrap().replacen("_max_", "_", 1); let name = name.split_once('_').unwrap().1;
        // compressing again must give the same original, and info() its hash, at both levels
        for l in [fitszip::Level::Fast, fitszip::Level::Max] {
            let c = fitszip::compress(&data, l); let i = fitszip::info(&c).unwrap().unwrap();
            assert_eq!(i.sha256.iter().map(|b| format!("{b:02x}")).collect::<String>(), sums[name], "{}", f.display());
            assert!(fitszip::decompress(&c).unwrap() == data);
        }
        n += 1;
    }
    assert_eq!(n, 70);
}
