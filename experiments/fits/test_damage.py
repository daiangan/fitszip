"""Damages a real .fq file in many ways and checks that fitsq always refuses it and writes nothing.
Usage: test_damage.py in.fits [trials]"""
import sys, os, random, subprocess, tempfile
ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
FQ = os.path.join(ROOT, "target", "release", "fitszip.exe")
random.seed(1); n = int(sys.argv[2]) if len(sys.argv) > 2 else 90
with tempfile.TemporaryDirectory() as T:
    p = lambda x: os.path.join(T, x)
    subprocess.run([FQ, "c", sys.argv[1], p("a.fq")], check=True, capture_output=True)
    b = open(p("a.fq"), "rb").read(); missed = 0; msgs = {}
    for i in range(n):
        d = bytearray(b)
        if i % 3 == 0: d[random.randrange(len(d))] ^= 1 << random.randrange(8)
        elif i % 3 == 1: d = d[:random.randrange(len(d))]
        else: q = random.randrange(len(d) - 4096); d[q:q+4096] = bytes(4096)
        assert d != b
        open(p("bad.fq"), "wb").write(d)
        r = subprocess.run([FQ, "d", p("bad.fq"), p("bad.fits")], capture_output=True, text=True)
        m = r.stderr.strip(); msgs[m] = msgs.get(m, 0) + 1
        if r.returncode == 0 or os.path.exists(p("bad.fits")): missed += 1
    print(f"{n} damaged files, accepted: {missed}", msgs)
