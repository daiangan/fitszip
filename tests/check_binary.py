"""Checks a built program: reads every golden file, and compresses and restores one. Usage: check_binary.py COMMAND..."""
import hashlib, pathlib, subprocess, sys, tempfile

CMD = [str(pathlib.Path(a).resolve()) if pathlib.Path(a).is_file() else a for a in sys.argv[1:]]

def run(*a): return subprocess.run([*CMD, *map(str, a)], check=True, stdout=subprocess.PIPE, text=True).stdout
golden = pathlib.Path(__file__).parent / "golden"
sums = dict(reversed(l.split()) for l in (golden / "SHA256SUMS").read_text().splitlines() if l.strip())
print(run("--version").strip())
with tempfile.TemporaryDirectory() as d:
    d = pathlib.Path(d); n = 0; big = b""
    for f in sorted(golden.glob("*.fzip")):
        run("d", f, d / "out"); data = (d / "out").read_bytes(); n += 1
        assert hashlib.sha256(data).hexdigest() == sums[f.stem.replace("_max_", "_", 1).split("_", 1)[1]], f.name
        big = max(big, data, key=len)
    assert n > 0
    (d / "a.fits").write_bytes(big)
    for level in ([], ["--max"]):
        run("c", *level, d / "a.fits"); run("v", d / "a.fits.fzip"); run("d", d / "a.fits.fzip", d / "b.fits")
        assert (d / "b.fits").read_bytes() == big; (d / "a.fits.fzip").unlink()
print(n, "golden files read, round trip correct")
