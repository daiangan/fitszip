"""Hold-out sample: instruments never used while designing fitsq v0.6. The list was fixed before any measurement.
Members of archives are chosen by rule: FITS files of 0.5 to 70 MB, sorted by name, positions 1/3 and 2/3
(tar streams: the first two that qualify)."""
import os, sys, tarfile, urllib.parse, concurrent.futures as cf
import download_public as dp
from download_public import rl
dp.OUT = os.path.join(dp.ROOT, "data", "holdout")
EXT = (".fits", ".fit", ".fts", ".fits.gz", ".fits.fz", ".fit.gz")
FILES = {  # name: (record, file-name prefix)
 "allsky_dk": (3736793, "R_darksubtracted_JD2458939.4553613"), "gmn_meteor_8bit": (6786601, "FF_DE000C_20220630_222431"), "meteor_nl": (4044569, "2020-09-22T03:53:50"),
 "vlt_sphere": (7562348, "HD157338_2_dis_cl"), "lsst_height": (18929776, "ccd_height_map"), "cfht_y": (1400031, "F2218+0030"), "alma_gmaur": (3628656, "GMAurB4"),
 "vla_m81": (2581012, "m81.nat.mom0"), "wsrt_halogas": (3715549, "NGC0949-LR_mom1m"), "vlbi": (18988180, "S181C"), "chiron": (46482, "HIP_52678"),
}
ZIPS = {"liciacube": (14509702, "Source_Data"), "dawn_ceres": (4251217, "Ceres_maps_FITS"), "hst_ngc3862": (11122962, "ngc3862"), "telperion": (5248364, "mkn373"), "dipol2": (5767398, "MAXIJ1820"),
 "eshel": (23061568, "Testdata"), "rips": (3588493, "RIPS_2018"), "tofes": (17968312, "TOFES"), "uves": (17874437, "2D"), "moa": (8102655, "BW3_MOA"), "longmarch": (24127499, "LongMarch3")}
TARS = {"gmos": (56059, "J01130106"), "niris": (15491617, "NIRIS"), "hmi": (15491617, "HMI"), "wasp74": (3989223, "wasp74b"), "oukaimeden": (8102655, "BW3-Oukaimeden")}
ok = lambda n, s: n.lower().endswith(EXT) and 5e5 < s < 7e7 and not os.path.basename(n).startswith("._")
ext = lambda n: ".fits" + (n[-3:] if n[-3:] in (".gz", ".fz") else "")
def key(r, pre): return next(f["key"] for f in rl.files(r)["files"] if f["key"].startswith(pre))
def link(r, k): return f"https://zenodo.org/records/{r}/files/{urllib.parse.quote(k)}"
def one(n): r, p = FILES[n]; k = key(r, p); return dp.save(n + ext(k), rl.get(link(r, k)).read())
def zipped(n):
    r, p = ZIPS[n]; z = rl.openzip(r, key(r, p)); l = sorted((i.filename, i) for i in z.infolist() if ok(i.filename, i.file_size))
    if not l: return f"{n}: no FITS file qualifies"
    return "; ".join(dp.save(f"{n}_{j}{ext(l[k][0])}", z.read(l[k][1])) + " <- " + l[k][0][-45:] for j, k in enumerate(sorted({len(l) // 3, 2 * len(l) // 3})))
def tar(n):
    r, p = TARS[n]; o = []
    with tarfile.open(fileobj=rl.get(link(r, key(r, p))), mode="r|*") as t:
        for m in t:
            if m.isfile() and ok(m.name, m.size):
                o.append(dp.save(f"{n}_{len(o)}{ext(m.name)}", t.extractfile(m).read()) + " <- " + m.name[-45:])
                if len(o) == 2: break
    return "; ".join(o) or f"{n}: no FITS file qualifies"
if __name__ == "__main__":
    have = os.listdir(dp.OUT) if os.path.isdir(dp.OUT) else []; got = lambda n: any(h.startswith((n + ".", n + "_0")) for h in have)
    with cf.ThreadPoolExecutor(6) as ex:
        fs = {ex.submit(f, n): n for f, d in ((one, FILES), (zipped, ZIPS), (tar, TARS)) for n in d if not got(n)}
        for f in cf.as_completed(fs):
            try: print(f.result(), flush=True)
            except Exception as e: print("FAILED", fs[f], type(e).__name__, str(e)[:120], flush=True)
