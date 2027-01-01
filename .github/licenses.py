"""Writes the licences of the libraries inside the programs. Usage: licenses.py TARGET OUTPUT [cargo options]"""
import json, pathlib, subprocess, sys

target, output, *options = sys.argv[1:]
run = lambda *a: subprocess.run(["cargo", *a, "--locked", *options], check=True, stdout=subprocess.PIPE, encoding="utf-8").stdout
used = {tuple(l.split()[:2]) for l in run("tree", "--target", target, "-e", "normal", "--prefix", "none").splitlines() if l.strip()}
packages = {(p["name"], "v" + p["version"]): p for p in json.loads(run("metadata", "--format-version", "1"))["packages"]}
out, missing, seen = ["fitszip contains the following libraries. Where a choice of licences is offered, any of them applies."], [], {}
for k in sorted(used):
    p = packages[k]
    if p["name"] == "fitszip": continue
    root = pathlib.Path(p["manifest_path"]).parent
    texts = [f for f in sorted(root.rglob("*")) if f.is_file() and f.suffix.lower() in ("", ".txt", ".md") and any(w in f.name.upper() for w in ("LICENSE", "LICENCE", "COPYING", "NOTICE", "OFL", "UNLICENSE"))]
    if not texts: assert "Apache-2.0" in p["license"], p["name"]; missing.append(p["name"])
    out.append("=" * 100 + f"\n{p['name']} {p['version']}\nLicence: {p['license']}\n{p['repository'] or ''}")
    if not texts: out.append(f"Used under Apache-2.0, whose text is in this file. Authors: {', '.join(p['authors']) or 'see the repository'}")
    for f in texts:
        t = f.read_text("utf-8", "replace").strip(); first = seen.setdefault(t, f"{p['name']}, {f.name}"); here = first == f"{p['name']}, {f.name}"
        out.append(f"--- {f.name}\n" + (t if here else f"Same text as in {first}"))
pathlib.Path(output).write_text("\n\n".join(out) + "\n", "utf-8")
print(len(used) - 1, "libraries; without a licence file of their own:", ", ".join(missing) or "none")
