"""PLIO, the mode of fpack left out of bench_public.py: size on the integer files of the three public samples, with the same check of the data.
usage: fpack_plio.py"""
import json, os, tempfile
from concurrent.futures import ThreadPoolExecutor
import bench_public as b
RES = os.path.join(b.ROOT, "experiments", "fits", "results"); b.MODES = {"plio": ["-p"], "pliow": ["-p", "-w"]}
def one(a):
    d, r = a; p = os.path.join(b.ROOT, "data", d, r["file"]); raw = open(p, "rb").read()
    with tempfile.TemporaryDirectory() as T: s, bad = b.fpack(p, raw, b.info(p), T)
    return {"file": f"{d}/{r['file']}", "best": r["fpack"][r["best"]], "fast": r["fast"], "max": r["max"], "plio": s, "failed": sorted(bad)}
if __name__ == "__main__":
    L = [(d, r) for d in ("public", "holdout", "holdout2") for r in json.load(open(os.path.join(RES, d + "_v07.json"))) if r["fpack"] and r["kind"] != "?" and int(r["kind"].split()[0]) > 0]
    with ThreadPoolExecutor(3) as ex: R = list(ex.map(one, L))
    json.dump(R, open(os.path.join(RES, "fpack_plio.json"), "w"), indent=1)
    ok = [r for r in R if r["plio"]]; print(len(R), "integer files,", len(ok), "with an exact PLIO copy; smaller than the best other mode:", [(r["file"], min(r["plio"].values()), r["best"], r["fast"]) for r in ok if min(r["plio"].values()) < r["best"]])
    print("smallest ratio to the best other mode", sorted(round(min(r["plio"].values()) / r["best"], 3) for r in ok)[:5])
