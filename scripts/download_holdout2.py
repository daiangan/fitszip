"""Third sample, for validating fitsq v0.7. The list was fixed before measuring any of these files.
Archive members follow the rule of download_holdout.py (positions 1/3 and 2/3 of the qualifying FITS files sorted by name)."""
import os, sys, bz2, json, re, urllib.parse, concurrent.futures as cf
import download_public as dp, download_holdout as h1
from download_public import rl
dp.OUT = os.path.join(dp.ROOT, "data", "holdout2")
LCO = {  # raw frames, public archive of Las Cumbres Observatory
 "lco_sinistro": "tfn1m001-fa11-20240305-0158-e00", "lco_sbig": "lsc0m409-kb98-20240305-0056-e00", "lco_qhy600": "tfn0m419-sq32-20240305-0172-e00",
 "lco_muscat4": "coj2m002-ep07-20240305-0100-e00", "lco_muscat3": "ogg2m001-ep02-20240302-0106-e00", "lco_floyds": "coj2m002-en12-20240305-0032-e00", "lco_nres": "tlvnrs04-fa18-20240305-0020-e00"}
URLS = {
 "aia_94.fits.fz": "http://jsoc.stanford.edu/data/aia/synoptic/2023/03/05/H0000/AIA20230305_0000_0094.fits",
 "aia_171.fits.fz": "http://jsoc.stanford.edu/data/aia/synoptic/2023/03/05/H0000/AIA20230305_0000_0171.fits",
 "ps1_stack.fits.fz": "https://ps1images.stsci.edu/rings.v3.skycell/2381/053/rings.v3.skycell.2381.053.stk.r.unconv.fits",
 "sdss_frame_r.fits.bz2": "https://data.sdss.org/sas/dr17/eboss/photoObj/frames/301/1000/1/frame-r-001000-1-0100.fits.bz2",
 "sdss_frame_z.fits.bz2": "https://data.sdss.org/sas/dr17/eboss/photoObj/frames/301/1000/1/frame-z-001000-1-0100.fits.bz2"}
FILES = {"emerlin": (7665247, "RR12002_C_001"), "stis_dotau": (6408903, "DO_Tau_STIS"), "alma_mom1": (6408903, "DOTau_CS_automask"), "irdis_dotau": (6408903, "DOTau_IDF-RDI"),
 "herschel_smc": (7392275, "SMC_SED_Temp"), "hinode_sp": (20819321, "Hinode_SOT_SP_20061213"), "muse_maps": (17829726, "AGC192040"), "adapt_solar": (8216027, "adapt40411"),
 "fluorescence": (10518962, "Data_POMC"), "neutron_ct": (15576947, "f1_00010_final"), "wfc3_sim": (14898032, "simulated_WFC3IR_F125W"), "alma_iras": (20913729, "IRAS07299.cycle4"), "alma_logo": (4460128, "logo_cube")}
ZIPS = {"galex": (13337911, "galex_diffuse_+60"), "hwo_sim": (20837133, "01_survey"), "ceres_psr": (11908583, "PSR"), "frank": (6686456, "frank"), "mkt": (21869650, "Fig_3_4_5_8"), "earthshine": (25592697, "Earthshine"),
 "cosmos_web": (25080960, "PPM"), "eidc_sphere": (6902628, "EIDC_datasets_sphere"), "sphere_ccf": (25305191, "oshaughnessy"), "yrs_aurora": (24430839, "YRS_2017"), "root_oct": (17766299, "FITS"), "swift": (14238890, "Swift")}
def lco(n):
    # a date and an instrument keep the archive query fast
    f = LCO[n]; d = f.split("-")[2]; iso = f"{d[:4]}-{d[4:6]}-"; day = int(d[6:])
    r = []; q = f"https://archive-api.lco.global/frames/?public=true&reduction_level=0&limit=100&instrument_id={f.split('-')[1]}&start={iso}{day:02d}&end={iso}{day + 2:02d}"
    while q: j = json.load(rl.get(q)); r += j["results"]; q = j.get("next")
    return dp.save(n + ".fits.fz", rl.get(next(x["url"] for x in r if x["filename"].startswith(LCO[n]))).read())
def url(n): d = rl.get(URLS[n]).read(); return dp.save(n[:-4], bz2.decompress(d)) if n.endswith(".bz2") else dp.save(n, d)
def one(n):
    r, p = FILES[n]; k = h1.key(r, p); return dp.save(n + h1.ext(k), rl.get(h1.link(r, k)).read())
if __name__ == "__main__":
    h1.ZIPS = ZIPS; have = os.listdir(dp.OUT) if os.path.isdir(dp.OUT) else []; got = lambda n: any(h.startswith((n.split(".")[0] + ".", n + "_0")) for h in have)
    with cf.ThreadPoolExecutor(6) as ex:
        fs = {ex.submit(f, n): n for f, d in ((lco, LCO), (url, URLS), (one, FILES), (h1.zipped, ZIPS)) for n in d if not got(n)}
        for f in cf.as_completed(fs):
            try: print(f.result(), flush=True)
            except Exception as e: print("FAILED", fs[f], type(e).__name__, str(e)[:120], flush=True)
