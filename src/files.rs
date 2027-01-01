//! Reading and writing files, shared by the command line and the window.
use std::{fmt, fs, io::{self, Write}, path::{Path, PathBuf}};

pub const EXT: &str = ".fzip";

#[derive(Debug)]
pub enum Fail {
    Read(PathBuf, io::Error),
    Write(PathBuf, io::Error),
    SameFile,
    /// The compressed data could not be read.
    Packed(PathBuf, fitszip::Error),
    /// The result did not decompress to the original. Nothing is written.
    RoundTrip,
}
impl fmt::Display for Fail {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Fail::Read(p, e) => write!(f, "cannot read {}: {e}", p.display()),
            Fail::Write(p, e) => write!(f, "cannot write {}: {e}", p.display()),
            Fail::SameFile => f.write_str("input and output are the same file"),
            Fail::Packed(p, e) => write!(f, "{}: {e}", p.display()),
            Fail::RoundTrip => f.write_str("internal error: round trip mismatch, nothing written"),
        }
    }
}

pub fn read(p: &Path) -> Result<Vec<u8>, Fail> { fs::read(p).map_err(|e| Fail::Read(p.into(), e)) }

/// Writes to a temporary sibling and renames it, so an interrupted run never leaves a partial output.
pub fn write(input: &Path, out: &Path, data: &[u8]) -> Result<(), Fail> {
    if matches!((fs::canonicalize(input), fs::canonicalize(out)), (Ok(x), Ok(y)) if x == y) { return Err(Fail::SameFile); }
    let mut tmp = out.as_os_str().to_owned();
    tmp.push(format!(".{}.tmp", std::process::id()));
    let tmp = PathBuf::from(tmp);
    let r = (|| { let mut f = fs::File::create_new(&tmp)?; f.write_all(data)?; f.sync_all()?; drop(f); fs::rename(&tmp, out) })();
    r.map_err(|e| { let _ = fs::remove_file(&tmp); Fail::Write(out.into(), e) })
}
