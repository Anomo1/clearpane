"""Harder surroundings: a USB drive without NTFS, a weak computer (two slow cores), screens with other scaling. Prints only failures, numbers and a total."""
import sys, time, shutil, hashlib
sys.path.insert(0, str(__import__("pathlib").Path(__file__).parent))
from harness import *
from test_viewer import ok, results, ctl
from test_panels import key, until, toast, shown, KEY
from test_editor import E, press, ready
import numpy as np
from PIL import Image
T, O = ROOT / "testdata", ROOT / "out"; U = Path(r"D:/ClearpaneTest/usb")
md = lambda p: hashlib.md5(p.read_bytes()).hexdigest()
left = lambda: [p.name for p in U.glob(".clear*")]
def usb(h):
    """exFAT knows no ReplaceFileW the way NTFS does, and its recycle bin is another one."""
    shutil.rmtree(U, ignore_errors=True); U.mkdir(parents=True); p, q, f = U / "a photo.jpg", U / "b other.jpg", U / "c film.mp4"; shutil.copy(T / "photo12.jpg", p); Image.open(p).resize((1600, 1200)).save(q, quality=92); shutil.copy(T / "still.mp4", f); m = md(p)
    a = h.app(inst="-usb", env={"CLEARPANE_DATA": str(O / "data-usb")}); a.ask("mods none"); a.resize(1400, 900)
    t = time.time(); a.open(p); shown(a, p.name); print(f"photo on the USB drive shown after {(time.time() - t) * 1e3:.0f} ms")
    key(a, "E"); ready(a); key(a, "R"); a.ask(f"editto {U / 'z copy.jpg'}"); ok("USB: saves a copy", until(lambda: (U / "z copy.jpg").exists() and E(a) is None, 20), a.stats()["toast"]); ok("USB: original untouched", md(p) == m); ok("USB: nothing left over", not left(), left())
    a.open(p); shown(a, p.name); key(a, "E"); ready(a); key(a, "R"); key(a, "R"); a.ask(f"editto {U / 'z copy.jpg'}"); ok("USB: over an older copy", until(lambda: E(a) is None, 20) and until(lambda: Image.open(U / "z copy.jpg").size[0] > Image.open(U / "z copy.jpg").size[1], 5), a.stats()["toast"]); ok("USB: nothing left over then", not left(), left())
    size = Image.open(q).size; a.open(q); shown(a, q.name); key(a, "E"); ready(a); key(a, "R"); n = md(q); a.ask("editreplace"); time.sleep(.2); r = until(lambda: q.exists() and (Image.open(q).size == size[::-1] or "recycle bin" in (a.stats()["toast"] or "")), 25); ok("USB: replaced, or refused in plain words with the original in place", r and (Image.open(q).size == size[::-1] or md(q) == n), a.stats()["toast"]); print("replacing on the USB drive:", "done" if Image.open(q).size == size[::-1] else a.stats()["toast"]); ok("USB: nothing left over after replacing", until(lambda: not left(), 5), left())
    if E(a): key(a, "ESC"); (E(a) or {}).get("asking") and press(a, "Discard")
    a.open(f); shown(a, f.name); key(a, "E"); ok("USB: film editor", until(lambda: (E(a) or {}).get("film"), 8)); key(a, "R"); a.ask(f"editto {U / 'z film.mp4'}"); ok("USB: film saved", until(lambda: (U / "z film.mp4").exists() and not ctl(a, "Cancel"), 60), a.stats()["toast"]); ok("USB: nothing left over after the film", not left(), left())
    a.ask("quit"); a.close(); shutil.rmtree(U, ignore_errors=True)
def weak(h):
    """Two cores at low priority. This is not a real laptop: memory, graphics card and drive stay fast."""
    def start(*f): a = h.app(*f, inst="-weak", env={"CLEARPANE_DATA": str(O / "data-weak")}); slow(a); return a
    def slow(a): k.SetProcessAffinityMask(W.HANDLE(a.proc.hp), C.c_size_t(3)); k.SetPriorityClass(W.HANDLE(a.proc.hp), 0x4000)
    a = start(); a.ask("mods none"); a.resize(1400, 900); g = {}
    for n in ("photo12.jpg", "carina25.jpg"):
        rows = []
        for _ in range(8): a.ask("hide"); time.sleep(.05); a.open(T / n); rows.append(a.wait(lambda s: "sharp drawn" in s["marks"], 60)["marks"])
        g[n] = [np.median([r[x] for r in rows]) for x in ("first drawn", "sharp drawn")]; print(f"two slow cores, {n}: first {g[n][0]:.0f} ms, sharp {g[n][1]:.0f} ms")
    ok("weak: 12 megapixels within 250 ms", g["photo12.jpg"][0] < 250, g); a.open(T / "carina25.jpg"); shown(a, "carina25.jpg"); lag = []
    for i in range(80): a.wheel(120 if i // 10 % 2 == 0 else -120, 700, 450); t = time.time(); a.stats(); lag.append((time.time() - t) * 1e3); time.sleep(.016)
    print(f"two slow cores, answers while zooming 81 megapixels: median {np.median(lag):.1f} ms, longest {max(lag):.0f} ms"); ok("weak: never stuck", max(lag) < 120, max(lag))
    a.open(T / "photo12.jpg"); shown(a, "photo12.jpg"); key(a, "E"); ready(a); press(a, "Light"); c = ctl(a, "Exposure"); a.down(c[1] + c[3] * .6, c[2] + 12); ms = []
    for i in range(50): a.move(c[1] + c[3] * (.6 + .3 * np.sin(i / 8)), c[2] + 12, True); time.sleep(.03); ms.append(E(a)["ms"])
    a.up(c[1] + c[3] * .6, c[2] + 12); print(f"two slow cores, preview while dragging exposure: median {np.median(ms):.0f} ms, longest {max(ms):.0f} ms"); ok("weak: the editor follows", np.median(ms) < 100, np.median(ms)); a.ask("quit"); a.close()
def scaling(h):
    """The window goes to a screen with another scaling while something is open. Needs two such screens to be sure, this only changes the number."""
    a = h.app(inst="-scale", env={"CLEARPANE_DATA": str(O / "data-scale")}); a.ask("mods none"); a.resize(1400, 1000); shots = []
    def inside(what):
        w, hh = a.size(); v = [x for x in json.loads(a.ask("controls")) if x[4] > 0]; out = [x[:5] for x in v if x[1] < -1 or x[2] < -1 or x[1] + x[3] > w + 1 or x[2] + x[4] > hh + 1]; ok(f"{what}: every control is inside the window", not out or "strip" in what, out[:4])
        b = [x for x in v if x[0] not in ("Film strip", "Position") and x[3] > 0]; hit = [(x[0], y[0]) for i, x in enumerate(b) for y in b[i + 1:] if min(x[1] + x[3], y[1] + y[3]) - max(x[1], y[1]) > 3 and min(x[2] + x[4], y[2] + y[4]) - max(x[2], y[2]) > 3 and not (x[1] <= y[1] and x[2] <= y[2] and x[1] + x[3] >= y[1] + y[3] and x[2] + x[4] >= y[2] + y[4]) and not (y[1] <= x[1] and y[2] <= x[2] and y[1] + y[3] >= x[1] + x[3] and y[2] + y[4] >= x[2] + x[4])]; ok(f"{what}: no control lies on another", not hit, hit[:4])
    def snap(n): time.sleep(.5); a.move(600, 500); time.sleep(.3); g = Window.grab(a); Image.fromarray(g).save(O / f"sc_{n}.png"); shots.append(n)
    a.open(T / "photo12.jpg"); shown(a, "photo12.jpg")
    for s in (1.0, 1.5, 2.0, 1.25, 1.0): a.ask(f"scale {s}"); a.resize(1400, 1000); a.move(600, 700); time.sleep(.4); inside(f"photo at {s:.0%}")
    key(a, "E"); ready(a)
    for s in (1.5, 2.0, 1.0): a.ask(f"scale {s}"); a.move(600, 400); time.sleep(.5); inside(f"photo editor at {s:.0%}"); s == 2.0 and snap("editor")
    key(a, "ESC"); a.open(T / "still.mp4"); shown(a, "still.mp4")
    for s in (1.5, 2.0): a.ask(f"scale {s}"); a.move(600, 700); time.sleep(.4); inside(f"film at {s:.0%}"); s == 2.0 and snap("film")
    key(a, "E"); until(lambda: (E(a) or {}).get("film"), 8)
    for s in (2.0, 1.0, 1.5): a.ask(f"scale {s}"); time.sleep(.5); inside(f"film editor at {s:.0%}"); s == 1.5 and snap("filmeditor")
    a.ask("quit"); a.close()
if __name__ == "__main__":
    with Hidden() as h: [f(h) for f in (usb, weak, scaling) if len(sys.argv) < 2 or f.__name__ in sys.argv[1:]]
    [shutil.rmtree(O / f"data-{n}", ignore_errors=True) for n in ("usb", "weak", "scale")]; print(f"{sum(results)} of {len(results)} passed"); sys.exit(sum(results) != len(results))
