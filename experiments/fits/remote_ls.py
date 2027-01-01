"""Zenodo helpers: list a zip or fetch single members with HTTP range requests, without downloading the archive.
usage: remote_ls.py ls record [name-substring] | remote_ls.py get record zipname member outpath"""
import sys, io, json, zipfile, urllib.request, urllib.parse
UA = {"User-Agent": "fits-survey"}
def get(u, r=None):
    return urllib.request.urlopen(urllib.request.Request(u, headers={**UA, **({"Range": f"bytes={r[0]}-{r[1]}"} if r else {})}), timeout=60)
class Remote(io.RawIOBase):
    def __init__(s, u, n): s.u, s.n, s.p, s.c = u, n, 0, (0, b"")
    def seekable(s): return True
    def readable(s): return True
    def tell(s): return s.p
    def seek(s, o, w=0): s.p = o if w == 0 else (s.p + o if w == 1 else s.n + o); return s.p
    def read(s, k=-1):
        if k < 0: k = s.n - s.p
        k = min(k, s.n - s.p)
        a, b = s.c
        if not (a <= s.p and s.p + k <= a + len(b)):
            r = get(s.u, (s.p, min(s.n, s.p + max(k, 1 << 20)) - 1))
            if r.status != 206: raise SystemExit("server ignores range requests")
            s.c = (s.p, r.read()); a, b = s.c
        o = b[s.p - a:s.p - a + k]; s.p += len(o); return o
def files(rec): return json.load(get(f"https://zenodo.org/api/records/{rec}"))
def openzip(rec, name):
    f = next(f for f in files(rec)["files"] if f["key"] == name)
    return zipfile.ZipFile(Remote(f"https://zenodo.org/records/{rec}/files/{urllib.parse.quote(name)}", f["size"]))
if __name__ == "__main__":
    if sys.argv[1] == "ls":
        d = files(sys.argv[2]); print("##", sys.argv[2], d["metadata"]["title"][:90], "|", (d["metadata"].get("license") or {}).get("id"))
        done = 0
        for f in d["files"]:
            print("  ", f["key"][:70], round(f["size"] / 1e6, 1), "MB")
            if f["key"].endswith(".zip") and done < 3 and (len(sys.argv) < 4 or sys.argv[3] in f["key"]):
                done += 1
                try:
                    l = [i for i in openzip(sys.argv[2], f["key"]).infolist() if not i.is_dir()]
                    print("      ", len(l), "entries;", [(i.filename[-60:], round(i.file_size / 1e6, 1)) for i in l[:: max(1, len(l) // 4)][:5]])
                except Exception as e: print("      ", type(e).__name__, e)
    else:
        z = openzip(sys.argv[2], sys.argv[3]); d = z.read(sys.argv[4]); open(sys.argv[5], "wb").write(d); print(len(d), sys.argv[5])
