use fitszip::{compress, decompress, info, Level};
use std::{env, fs, io::{Read, Write}, path::{Path, PathBuf}, process::ExitCode, time::Instant};

const USAGE: &str = "Lossless compressor for FITS files

usage: fitszip c [--max] FILE [OUT]   compress; the result is checked before it is written
       fitszip d FILE [OUT]           decompress; nothing is written if the file is damaged
       fitszip v FILE...              verify compressed files without writing anything

--max  smaller, but up to 3 times slower in both directions
OUT    defaults to FILE.fzip when compressing, and to FILE without .fzip when decompressing.
       A default name never overwrites an existing file; a name you give does.
Input compressed with gzip is expanded first: decompressing then returns the plain FITS file.";
const EXT: &str = ".fzip";

fn read(p: &str) -> Result<Vec<u8>, String> { fs::read(p).map_err(|e| format!("cannot read {p}: {e}")) }
fn read_any(p: &str) -> Result<Vec<u8>, String> {
    let raw = read(p)?;
    if !raw.starts_with(&[0x1f, 0x8b]) { return Ok(raw); }
    let mut o = Vec::new();
    flate2::read::MultiGzDecoder::new(&raw[..]).read_to_end(&mut o).map_err(|e| format!("cannot gunzip {p}: {e}"))?;
    Ok(o)
}
/// Writes to a temporary sibling and renames it, so an interrupted run never leaves a partial output.
fn write(input: &str, out: &str, data: &[u8]) -> Result<(), String> {
    let same = |a: &str, b: &str| matches!((fs::canonicalize(a), fs::canonicalize(b)), (Ok(x), Ok(y)) if x == y);
    if same(input, out) { return Err("input and output are the same file".into()); }
    let mut tmp = Path::new(out).as_os_str().to_owned();
    tmp.push(format!(".{}.tmp", std::process::id()));
    let tmp = PathBuf::from(tmp);
    let r = (|| { let mut f = fs::File::create_new(&tmp)?; f.write_all(data)?; f.sync_all()?; drop(f); fs::rename(&tmp, out) })();
    r.map_err(|e| { let _ = fs::remove_file(&tmp); format!("cannot write {out}: {e}") })
}
/// The name given by the user, or the default one if it is free.
fn target(given: &[&str], default: Option<String>) -> Result<String, String> {
    if let [o] = given { return Ok(o.to_string()); }
    let d = default.ok_or_else(|| format!("the name does not end in {EXT}: say where to write the result"))?;
    if Path::new(&d).exists() { return Err(format!("{d} already exists; give an output name to overwrite it")); }
    Ok(d)
}
fn run(a: &[&str]) -> Result<(), String> {
    match a {
        ["c", "--max", input, out @ ..] if out.len() < 2 => pack(input, out, Level::Max),
        ["c", input, out @ ..] if out.len() < 2 && !input.starts_with('-') => pack(input, out, Level::Fast),
        ["d", input, out @ ..] if out.len() < 2 => {
            let out = target(out, input.strip_suffix(EXT).map(String::from))?;
            let c = read(input)?;
            let data = decompress(&c).map_err(|e| format!("{input}: {e}"))?;
            if matches!(info(&c), Ok(None)) { eprintln!("warning: {input} uses an old format without checksum; integrity not verified"); }
            write(input, &out, &data)
        }
        ["v", files @ ..] if !files.is_empty() => {
            let mut bad = 0;
            for f in files {
                match read(f).and_then(|c| verify(&c)) { Ok((n, h)) => println!("OK  {n} B  sha256 {h}  {f}"), Err(e) => { bad += 1; eprintln!("BAD {f}: {e}"); } }
            }
            if bad > 0 { Err(format!("{bad} of {} files failed", files.len())) } else { Ok(()) }
        }
        ["--version" | "-V"] => { println!("fitszip {}", env!("CARGO_PKG_VERSION")); Ok(()) }
        ["--help" | "-h"] => { println!("{USAGE}"); Ok(()) }
        _ => Err(format!("wrong arguments\n\n{USAGE}")),
    }
}
fn verify(c: &[u8]) -> Result<(u64, String), String> {
    decompress(c).map_err(|e| e.to_string())?;
    let i = info(c).map_err(|e| e.to_string())?.ok_or("it decodes, but this old format has no checksum to verify")?;
    Ok((i.original_len, i.sha256.iter().map(|b| format!("{b:02x}")).collect()))
}
fn pack(input: &str, out: &[&str], level: Level) -> Result<(), String> {
    let out = target(out, Some(format!("{input}{EXT}")))?;
    let data = read_any(input)?;
    let t = Instant::now(); let c = compress(&data, level); let tc = t.elapsed().as_secs_f64();
    let t = Instant::now();
    if decompress(&c).as_deref() != Ok(&data[..]) { return Err("internal error: round trip mismatch, nothing written".into()); }
    let td = t.elapsed().as_secs_f64();
    write(input, &out, &c)?;
    println!("{} B -> {} B  ({:.2}%)  compress {tc:.1}s  decompress {td:.1}s  roundtrip OK", data.len(), c.len(), 100.0 * c.len() as f64 / data.len().max(1) as f64);
    Ok(())
}
fn main() -> ExitCode {
    let a: Vec<String> = env::args().skip(1).collect();
    match run(&a.iter().map(String::as_str).collect::<Vec<_>>()) { Ok(()) => ExitCode::SUCCESS, Err(e) => { eprintln!("fitszip: {e}"); ExitCode::FAILURE } }
}
