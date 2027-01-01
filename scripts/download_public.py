"""Small varied sample of public FITS files (many cameras) into data/public/. Existing files are kept. See docs/LOG.md section 24."""
import os, sys, tarfile, urllib.request, urllib.parse, concurrent.futures as cf
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, os.path.join(ROOT, "experiments", "fits"))
import remote_ls as rl
OUT = os.path.join(ROOT, "data", "public")
HF = "https://huggingface.co/datasets/AstroCompress/{}/resolve/main/"
AD = "https://raw.githubusercontent.com/astropy/astropy-data/HEAD/"
URL = {  # name: url
 "keck_lris.fits": HF.format("GBI-16-2D") + "data/LR.20051204.41155.fits",
 "hst_acs_raw.fits": HF.format("SBI-16-2D") + "data/j6la01umq_raw.fits",
 "jwst_nircam_uncal.fits": HF.format("SBI-16-3D") + "data/jw02107020001_04101_00001_nrcb1_uncal.fits",
 "sdss_cube.fits": HF.format("GBI-16-4D") + "data/cube_center_run1752_camcol1_f360_2-5-800-800.fits",
 "sbig_m13.fits": AD + "tutorials/FITS-images/M13_blue_0001.fits",
 "sbig_m13_stack.fits": AD + "tutorials/FITS-images/stacked_M13_blue.fits",
 "dss_horsehead.fits": AD + "tutorials/FITS-images/HorseHead.fits",
 "dss_float.fits": AD + "tutorials/celestial-coords1/tailored_dss.22.29.38.50-20.50.13_60arcmin.fits",
 "2mass_j.fits": AD + "galactic_center/gc_2mass_j.fits",
 "spitzer.fits": AD + "photometry/spitzer_example_image.fits",
 "m105_rgb.fits": "https://raw.githubusercontent.com/astropy/photutils-datasets/HEAD/data/isophote/M105-S001-RGB.fits",
 "hst_wfpc2.fits": "https://fits.gsfc.nasa.gov/samples/WFPC2u5780205r_c0fx.fits",
 "hst_nicmos.fits": "https://fits.gsfc.nasa.gov/samples/NICMOSn4hk12010_mos.fits",
 "euve.fits": "https://fits.gsfc.nasa.gov/samples/EUVEngc4151imgx.fits",
}
URL.update({l.split()[0]: HF.format("GBI-16-2D-Legacy") + l.split()[1] for l in open(os.path.join(ROOT, "scripts", "public_legacy.txt")) if l.strip()})
ZIP = {  # name: (zenodo record, zip, member suffix)
 "stellina_imx178_m23.fits": (6976944, "M23-20220719.zip", "img-0055r.fits"), "stellina_imx178_m82.fits": (6874896, "M82-20220509.zip", "img-0045.fits"),
 "panoptes_dslr.fits.fz": (24466636, "test_image.zip", ".fz"), "steward_track.fits": (8102655, "StewardObservatoryLEOSatSurvey_BW3.zip", "BLUEWALKER-3_Tracking-0032.fit"),
 "ctio09_cal.fits": (8102655, "CTIO 0.9m-20230630T185117Z-001.zip", "n2_028_cal.fits"), "alfosc_light.fits": (7744446, "imaging.zip", "ALEb190095.fits"),
 "alfosc_bias.fits": (7744446, "imagingcalibs.zip", "bias.fits"), "alfosc_flat.fits": (7744446, "imagingcalibs.zip", "flatr.fits"),
}
TAR = {  # name prefix: (record, archive, files to take); the stream is cut as soon as they are read
 "msum_ccd": (3245296, "example-thermo-electric.tar.bz2", 3), "deldel": (24330573, "delDel.tar.gz", 2), "bw3_tar": (8102655, "BW3_20221112.tar.gz", 1),
 "ckoirama": (8102655, "BW3_Ckoirama_data.tgz", 2), "ddoti": (8102655, "BW3_DDOTI_data.tgz", 1), "simon_ir": (25461038, "SIMON_20120828.tar", 2),
}
def save(name, data):
    os.makedirs(OUT, exist_ok=True); p = os.path.join(OUT, name)
    with open(p + ".part", "wb") as f: f.write(data)
    os.replace(p + ".part", p); return f"{name} {len(data)/1e6:.1f} MB"
def url(n): return save(n, rl.get(URL[n]).read())
def zipm(n):
    r, z, m = ZIP[n]; a = rl.openzip(r, z); return save(n, a.read(next(i for i in a.namelist() if i.endswith(m) and "__MACOSX" not in i)))
def tar(n):
    r, a, k = TAR[n]; o = []
    with tarfile.open(fileobj=rl.get(f"https://zenodo.org/records/{r}/files/{urllib.parse.quote(a)}"), mode="r|*") as t:
        for m in t:
            b = os.path.basename(m.name).lower()
            if m.isfile() and not b.startswith("._") and m.size < 80e6 and any(b.endswith(e) for e in (".fits", ".fit", ".fts", ".fits.fz", ".fits.gz")):
                e = ".fits" + (b[-3:] if b[-3:] in (".fz", ".gz") else ""); o.append(save(f"{n}_{len(o)}{e}", t.extractfile(m).read()) + " <- " + os.path.basename(m.name))
                if len(o) == k: break
    return "; ".join(o)
if __name__ == "__main__":
    have = os.listdir(OUT) if os.path.isdir(OUT) else []
    jobs = [(url, n) for n in URL if n not in have] + [(zipm, n) for n in ZIP if n not in have] + [(tar, n) for n in TAR if not any(h.startswith(n + "_0") for h in have)]
    with cf.ThreadPoolExecutor(5) as ex:
        fs = {ex.submit(f, n): n for f, n in jobs}
        for f in cf.as_completed(fs):
            try: print(f.result(), flush=True)
            except Exception as e: print("FAILED", fs[f], type(e).__name__, e, flush=True)
