"""Times viewers on an invisible desktop: from starting the process to the picture being in the window.
Only for programs that take a file on the command line: "recognisable" means "stays close to its own last frame", not "shows the file".
Windows Photos ignores a file given that way and shows an empty page: race it with race_fair.py, which checks the real picture."""
import sys, time, json, threading
sys.path.insert(0, "tools")
from harness import *
import numpy as np
from PIL import Image
Image.MAX_IMAGE_PIXELS = None
T = ROOT / "testdata"
if not (T / "photo12.jpg").exists():
    im = Image.open(T / "carina25.jpg").crop((3000, 1500, 7000, 4500)).resize((4000, 3000)); im.save(T / "photo12.jpg", quality=92, subsampling=2)
L = os.environ["LOCALAPPDATA"]; SC = Path(sys.argv[1])
VIEW = {
    "clearpane": EXE,
    "vipsdisp": Path(L) / "Programs/vipsdisp/bin/vipsdisp.exe",
    "quickview": SC / "dl/qv/QuickView.exe",
}
def small(a):
    h, w = a.shape[:2]; a = a[h // 5: h * 4 // 5, w // 5: w * 4 // 5].astype(np.float32)
    h, w = a.shape[0] // 8 * 8, a.shape[1] // 8 * 8
    return a[:h, :w].reshape(h // 8, 8, w // 8, 8, 3).mean((1, 3))
def race(h, name, exe, f, limit):
    env = {"CLEARPANE_INSTANCE": "-race", "CLEARPANE_TEST": "1"}
    t0 = time.perf_counter()
    try: p = h.run(exe, f, env=env)
    except OSError as e: return f"could not start: {e}"
    shots, best = [], None
    while time.perf_counter() - t0 < limit:
        ws = [w for w in h.windows(p.pid) if w.size()[0] > 300]
        if not ws:
            ws = [w for w in h.windows() if w.size()[0] > 300]
        if ws:
            w = max(ws, key=lambda w: w.size()[0] * w.size()[1]); a = w.grab()
            if a is not None: shots.append((time.perf_counter() - t0, small(a))); best = a
        time.sleep(0.004)
    if not shots: r = "no window"
    else:
        fin = shots[-1][1]; Image.fromarray(best).save(ROOT / "out" / f"race_{name}_{Path(f).stem}.png")
        good = [(t, float(np.abs(s - fin).mean()) if s.shape == fin.shape else 99) for t, s in shots]
        def since(th):
            t = None
            for a, d in good:
                if d < th: t = a if t is None else t
                else: t = None
            return t
        ok = fin.std() > 8
        r = {"window": round(shots[0][0], 2), "recognisable": round(since(max(4, fin.std() * .25)), 2), "final": round(since(0.8), 2), "shots": len(shots), "picture": bool(ok)}
    k.TerminateProcess(p.hp, 1)
    return r
names = sys.argv[2].split(","); files = sys.argv[3].split(","); limit = float(sys.argv[4])
with Hidden("Race") as h:
    for f in files:
        for i in range(int(sys.argv[5]) if len(sys.argv) > 5 else 1):
            for n in names:  # apps take turns each round, so background load hits them alike
                print(f, n, race(h, n, VIEW[n], T / f, limit), flush=True); time.sleep(0.5)
