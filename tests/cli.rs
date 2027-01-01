//! The command line: default names, overwriting rules, damaged input.
use std::{fs, path::{Path, PathBuf}, process::Command};

fn run(dir: &Path, a: &[&str]) -> bool { Command::new(env!("CARGO_BIN_EXE_fitszip")).args(a).current_dir(dir).output().unwrap().status.success() }

#[test]
fn compress_verify_decompress() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("cli{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let data = b"not a FITS file, but any file must survive".repeat(50);
    fs::write(dir.join("a.fits"), &data).unwrap();
    assert!(run(&dir, &["c", "a.fits"]) && dir.join("a.fits.fzip").exists());
    assert!(!run(&dir, &["c", "a.fits"]), "a default name must not overwrite");
    assert!(run(&dir, &["c", "--max", "a.fits", "a.fits.fzip"]), "a given name may");
    assert!(run(&dir, &["v", "a.fits.fzip"]));
    assert!(!run(&dir, &["d", "a.fits.fzip"]), "the original must not be overwritten");
    assert!(run(&dir, &["d", "a.fits.fzip", "b.fits"]) && fs::read(dir.join("b.fits")).unwrap() == data);
    assert!(!run(&dir, &["c", "a.fits", "a.fits"]), "input and output are the same");
    let mut c = fs::read(dir.join("a.fits.fzip")).unwrap(); c[20] ^= 1; fs::write(dir.join("bad.fzip"), c).unwrap();
    assert!(!run(&dir, &["v", "bad.fzip"]) && !run(&dir, &["d", "bad.fzip", "bad.fits"]) && !dir.join("bad.fits").exists());
    for a in [&["c"][..], &["c", "--fast", "a.fits"], &["x", "a.fits"], &["d", "a.fits"], &[]] { assert!(!run(&dir, a), "{a:?}"); }
    assert_eq!(fs::read(dir.join("a.fits")).unwrap(), data);
    fs::remove_dir_all(&dir).unwrap();
}
