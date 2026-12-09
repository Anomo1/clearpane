"""Opening speed: n runs cold and warm, median and 95th percentile, from the click to the present call."""
import sys, time
sys.path.insert(0, "tools")
from harness import *
import numpy as np
T = ROOT / "testdata"
n = int(sys.argv[1]) if len(sys.argv) > 1 else 20
def show(name, rows):
    ks = [k for k in rows[0] if all(k in r for r in rows)]
    print(name, {k: f"{np.median([r[k] for r in rows]):.0f} / {np.percentile([r[k] for r in rows], 95):.0f}" for k in ks}, flush=True)
with Hidden() as h:
    a = h.app()
    for f in ["photo12.jpg", "carina25.jpg"]:
        rows = []
        for i in range(n):
            a.ask("hide"); time.sleep(0.05); a.open(T / f); rows.append(a.wait(lambda s: "sharp drawn" in s["marks"])["marks"])
        show("ready  " + f, rows)
    a.close()
    rows = []
    for i in range(max(5, n // 2)):
        a = h.app(T / "photo12.jpg"); rows.append(a.wait(lambda s: "sharp drawn" in s["marks"])["marks"]); a.close()
    show("closed photo12.jpg", rows)
