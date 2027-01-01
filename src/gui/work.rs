//! What the window does with files, apart from how it looks: finding them, naming the results and processing them.
use crate::files::{self, Fail, EXT};
use fitszip::Level;
use std::{collections::HashSet, fs, panic, path::{Path, PathBuf}, sync::{atomic::{AtomicBool, Ordering}, mpsc::Sender, Arc}};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode { Compress, Decompress }

#[derive(Debug)]
pub enum State {
    Waiting,
    Working,
    /// Size of the result, and whether it was checked. Files of releases 0.1 to 0.3 carry nothing to check them with.
    Done { out: PathBuf, size: u64, checked: bool },
    Skipped,
    Failed(Problem),
}
#[derive(Debug)]
pub enum Problem { File(Fail), Crash }

#[derive(Debug)]
pub struct Item {
    pub path: PathBuf,
    /// Where it goes inside another folder: the name of the file, or its path from the folder that was added, included.
    pub rel: PathBuf,
    pub size: u64,
    pub state: State,
}

/// What to do when a result already exists.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Existing { Skip, Replace, Rename }

pub struct Job { pub index: usize, pub input: PathBuf, pub out: PathBuf }
pub enum Event { Start(usize), End(usize, State), Finished }

pub fn kind(p: &Path) -> Option<Mode> {
    match p.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "fits" | "fit" | "fts" => Some(Mode::Compress),
        "fzip" => Some(Mode::Decompress),
        _ => None,
    }
}

/// The FITS and compressed files among the given files and folders, subfolders included.
pub fn scan(paths: &[PathBuf]) -> Vec<(Mode, Item)> {
    fn add(p: &Path, rel: PathBuf, out: &mut Vec<(Mode, Item)>) {
        let Ok(m) = fs::metadata(p) else { return };
        if m.is_dir() {
            let Ok(dir) = fs::read_dir(p) else { return };
            // Links to folders are not followed: they can form a loop.
            let mut inside: Vec<PathBuf> = dir.flatten().filter(|e| !(e.path().is_dir() && e.file_type().is_ok_and(|t| t.is_symlink()))).map(|e| e.path()).collect();
            inside.sort();
            for q in inside { if let Some(n) = q.file_name() { add(&q, rel.join(n), out); } }
        } else if let Some(k) = kind(p) {
            out.push((k, Item { path: p.into(), rel, size: m.len(), state: State::Waiting }));
        }
    }
    let mut out = Vec::new();
    for p in paths { add(p, p.file_name().map(PathBuf::from).unwrap_or_default(), &mut out); }
    out
}

/// The name of the result: with .fzip added, or without it.
fn result_name(p: &Path, mode: Mode) -> PathBuf {
    match mode {
        Mode::Compress => { let mut s = p.as_os_str().to_owned(); s.push(EXT); s.into() }
        Mode::Decompress => p.with_extension(""),
    }
}
/// a.fits.fzip -> a (2).fits.fzip
fn numbered(p: &Path, n: usize) -> PathBuf {
    let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let mut end = name.len();
    while let Some(i) = name[..end].rfind('.').filter(|&i| i > 0 && kind(Path::new(&name[..end])).is_some()) { end = i; }
    p.with_file_name(format!("{} ({n}){}", &name[..end], &name[end..]))
}
fn key(p: &Path) -> String { let s = p.to_string_lossy(); if cfg!(windows) { s.to_lowercase() } else { s.into_owned() } }

/// Chooses the output of each waiting file. `existing` says what to do with the results that are already there; without it,
/// returns how many there are, if any. Two files of the same batch never share an output.
pub fn plan(items: &mut [Item], mode: Mode, folder: Option<&Path>, existing: Option<Existing>) -> Result<Vec<Job>, usize> {
    let out = |i: &Item| result_name(&folder.map_or_else(|| i.path.clone(), |d| d.join(&i.rel)), mode);
    let waiting = |i: &Item| matches!(i.state, State::Waiting);
    let there = items.iter().filter(|i| waiting(i) && out(i).exists()).count();
    if there > 0 && existing.is_none() { return Err(there); }
    let (mut jobs, mut used) = (Vec::new(), HashSet::new());
    for (index, i) in items.iter_mut().enumerate().filter(|(_, i)| waiting(i)) {
        let first = out(i);
        let mut o = first.clone();
        if first.exists() && existing == Some(Existing::Skip) { i.state = State::Skipped; continue; }
        let mut n = 2;
        while used.contains(&key(&o)) || (o.exists() && (o != first || existing != Some(Existing::Replace))) { o = numbered(&first, n); n += 1; }
        used.insert(key(&o));
        jobs.push(Job { index, input: i.path.clone(), out: o });
    }
    Ok(jobs)
}

/// Compresses or decompresses one file. Nothing is written unless the result is right.
fn process(j: &Job, mode: Mode, level: Level) -> Result<State, Fail> {
    let data = files::read(&j.input)?;
    let (result, checked) = match mode {
        Mode::Compress => {
            let c = fitszip::compress(&data, level);
            if fitszip::decompress(&c).as_ref() != Ok(&data) { return Err(Fail::RoundTrip); }
            (c, true)
        }
        Mode::Decompress => {
            let bad = |e| Fail::Packed(j.input.clone(), e);
            (fitszip::decompress(&data).map_err(bad)?, fitszip::info(&data).map_err(bad)?.is_some())
        }
    };
    if let Some(d) = j.out.parent() { fs::create_dir_all(d).map_err(|e| Fail::Write(d.into(), e))?; }
    files::write(&j.input, &j.out, &result)?;
    Ok(State::Done { out: j.out.clone(), size: result.len() as u64, checked })
}

/// Runs the jobs one after another, each with all processor cores. Cancelling lets the current one finish.
pub fn run(jobs: Vec<Job>, mode: Mode, level: Level, cancel: Arc<AtomicBool>, tx: Sender<Event>, wake: impl Fn()) {
    for j in jobs {
        if cancel.load(Ordering::Relaxed) { break; }
        let _ = tx.send(Event::Start(j.index)); wake();
        let r = panic::catch_unwind(panic::AssertUnwindSafe(|| process(&j, mode, level)));
        let s = match r { Ok(Ok(s)) => s, Ok(Err(e)) => State::Failed(Problem::File(e)), Err(_) => State::Failed(Problem::Crash) };
        let _ = tx.send(Event::End(j.index, s)); wake();
    }
    let _ = tx.send(Event::Finished); wake();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("fitszip-gui-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d); fs::create_dir_all(d.join("in/sub")).unwrap(); d
    }
    fn items(p: &Path, m: Mode) -> Vec<Item> { scan(&[p.into()]).into_iter().filter(|(k, _)| *k == m).map(|(_, i)| i).collect() }
    fn go(items: &mut [Item], m: Mode, to: Option<&Path>, e: Option<Existing>) {
        let (tx, rx) = channel();
        run(plan(items, m, to, e).unwrap(), m, Level::Fast, Arc::default(), tx, || ());
        for e in rx { if let Event::End(i, s) = e { items[i].state = s; } }
    }

    #[test]
    fn names() {
        assert_eq!(result_name(Path::new("a.b.fits"), Mode::Compress), Path::new("a.b.fits.fzip"));
        assert_eq!(result_name(Path::new("a.b.fits.fzip"), Mode::Decompress), Path::new("a.b.fits"));
        for (a, b) in [("x/a.fits.fzip", "x/a (2).fits.fzip"), ("a_-9.90_1.fit", "a_-9.90_1 (2).fit"), ("a", "a (2)"), ("M 31.v2.FITS", "M 31.v2 (2).FITS")] {
            assert_eq!(numbered(Path::new(a), 2), Path::new(b));
        }
    }

    #[test]
    fn folders_round_trip_and_existing_results() {
        use Mode::*;
        let d = folder("trip"); let (input, packed, back) = (d.join("in"), d.join("packed"), d.join("back"));
        let text = b"any file must survive ".repeat(99);
        fs::write(input.join("a.fits"), &text).unwrap(); fs::write(input.join("sub/a.FIT"), &text[1..]).unwrap(); fs::write(input.join("notes.txt"), "x").unwrap();
        let mut l = items(&input, Compress);
        assert_eq!(l.len(), 2);
        go(&mut l, Compress, Some(&packed), None);
        assert!(l.iter().all(|i| matches!(i.state, State::Done { checked: true, .. })), "{l:?}");
        assert!(packed.join("in/sub/a.FIT.fzip").exists() && !input.join("a.fits.fzip").exists());
        let mut l = items(&packed.join("in"), Decompress);
        go(&mut l, Decompress, Some(&back), None);
        assert_eq!(fs::read(back.join("in/a.fits")).unwrap(), text); assert_eq!(fs::read(back.join("in/sub/a.FIT")).unwrap(), &text[1..]);

        // the results exist now: nothing happens without a decision
        let again = || items(&packed.join("in"), Decompress);
        fs::write(back.join("in/a.fits"), "mine").unwrap();
        assert!(matches!(plan(&mut again(), Decompress, Some(&back), None), Err(2)));
        let mut l = again(); go(&mut l, Decompress, Some(&back), Some(Existing::Skip));
        assert!(l.iter().all(|i| matches!(i.state, State::Skipped)));
        go(&mut again(), Decompress, Some(&back), Some(Existing::Rename));
        assert_eq!(fs::read(back.join("in/a (2).fits")).unwrap(), text); assert_eq!(fs::read(back.join("in/a.fits")).unwrap(), b"mine");
        go(&mut again(), Decompress, Some(&back), Some(Existing::Replace));
        assert_eq!(fs::read(back.join("in/a.fits")).unwrap(), text);

        // a damaged file is reported, writes nothing and does not stop the others
        let p = packed.join("in/a.fits.fzip"); let mut c = fs::read(&p).unwrap(); c[20] ^= 1; fs::write(&p, c).unwrap();
        let other = d.join("other"); let mut l = again(); go(&mut l, Decompress, Some(&other), None);
        assert!(matches!(l[0].state, State::Failed(Problem::File(Fail::Packed(..)))) && matches!(l[1].state, State::Done { .. }));
        assert!(!other.join("in/a.fits").exists() && other.join("in/sub/a.FIT").exists());
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn same_name_from_two_folders() {
        let d = folder("same"); fs::write(d.join("in/a.fits"), "1").unwrap(); fs::write(d.join("in/sub/a.fits"), "2").unwrap();
        let mut l: Vec<Item> = scan(&[d.join("in/a.fits"), d.join("in/sub/a.fits")]).into_iter().map(|x| x.1).collect();
        for e in [None, Some(Existing::Replace)] {
            let j = plan(&mut l, Mode::Compress, Some(&d), e).unwrap();
            assert_eq!([&j[0].out, &j[1].out], [&d.join("a.fits.fzip"), &d.join("a (2).fits.fzip")]);
        }
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn cancel_before_starting() {
        let (tx, rx) = channel();
        run(vec![Job { index: 0, input: "x".into(), out: "y".into() }], Mode::Compress, Level::Fast, Arc::new(true.into()), tx, || ());
        assert!(matches!(rx.iter().collect::<Vec<_>>()[..], [Event::Finished]));
    }
}
