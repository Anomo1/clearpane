"""Editing a gigapixel image, and opening the editor right after a cold start, many times."""
import sys, time, shutil
sys.path.insert(0, str(__import__("pathlib").Path(__file__).parent))
from harness import *
from test_viewer import ok, results
from test_panels import until, shown, KEY
from test_editor import E, still, typed, press, drag, T, O
import numpy as np
from PIL import Image
Image.MAX_IMAGE_PIXELS = None
OUT, DATA = Path("D:/ClearpaneTest/edit"), O / "data-edhuge"
def small(p, n=8):
    im = Image.open(p); im.draft("RGB", (im.width // n, im.height // n)); return im.size, np.asarray(im.convert("RGB")).astype(int)
def cold(h, n):
    bad = []
    for i in range(n):
        shutil.rmtree(DATA, ignore_errors=True); a = h.app(T / "photo12.jpg", inst="-cold", env={"CLEARPANE_DATA": str(DATA)}); a.ask("mods none"); shown(a, "photo12.jpg") if i % 2 else None; time.sleep((i % 6) * 0.03); a.key(KEY["E"])
        if not until(lambda: (E(a) or {}).get("ready"), 6): bad.append((i, a.ask("edit"), a.ask("stats")[:1500]))
        a.ask("quit"); a.close()
    ok(f"the editor opens after {n} cold starts", not bad, bad[:2])
def huge(h):
    f = T / "orion.jpeg"; W, H = Image.open(f).size; print(f"{f.name}: {W} x {H}"); shutil.rmtree(OUT, ignore_errors=True); OUT.mkdir(parents=True); shutil.rmtree(DATA, ignore_errors=True)
    a = h.app(inst="-edhuge", env={"CLEARPANE_DATA": str(DATA)}); a.ask("mods none"); a.ask("set cache_dir " + json.dumps("D:/ClearpaneTest/over")); a.resize(1600, 900); peak = [0]
    def mem(): s = a.stats(); peak[0] = max(peak[0], s["private_mb"] - s["gpu_mb"]); return s
    def edit(): a.open(f); shown(a, f.name); t = time.time(); a.key(KEY["E"]); r = until(lambda: mem() and (E(a) or {}).get("ready"), 120); ok("editor ready", r, (a.ask("edit"), a.stats()["toast"])); return time.time() - t
    def save(name):
        t = time.time(); a.ask(f"editto {OUT / name}"); r = until(lambda: mem()["shown"] == name and E(a) is None, 400); ok(f"{name} is saved", r, (a.ask("edit"), a.stats()["toast"])); return time.time() - t
    print(f"editor ready after {edit():.2f} s"); press(a, "Light"); press(a, "Exposure", .6); still(a); print(f"fine preview {E(a)['ms']:.0f} ms, {peak[0]} MB"); a.save(O / "ed_huge.png"); a.key(27); press(a, "Discard")
    edit(); typed(a, "Width in pixels", 3000); typed(a, "Height in pixels", 2000); r = E(a)["recipe"]["crop"]; s = save("crop.png"); print(f"cut out 3000 x 2000: {s:.1f} s")
    x, y = round(r["x"] - 1500 + W / 2), round(r["y"] - 1000 + H / 2); full = Image.open(f).convert("RGB"); q = np.asarray(Image.open(OUT / "crop.png").convert("RGB")).astype(int); g = np.asarray(full.crop((x, y, x + 3000, y + 2000))).astype(int); del full; ok("the cut out has exactly these pixels", np.abs(q - g).max() <= 3, np.abs(q - g).max())
    edit(); a.key(KEY["R"]); a.stats(); s = save("turned.jpg"); p0 = peak[0]; size, v = small(OUT / "turned.jpg"); _, o = small(f); o = np.rot90(o, -1); m = min(v.shape[0], o.shape[0]), min(v.shape[1], o.shape[1]); d = np.abs(v[:m[0], :m[1]] - o[:m[0], :m[1]]).mean()
    edit(); press(a, "Markup"); press(a, "Solid block"); t = a.stats(); pt = lambda x, y: (t["off"][0] + x * t["zoom"], t["off"][1] + y * t["zoom"]); drag(a, pt(20000, 20000), pt(30000, 24000)); press(a, "Arrow"); drag(a, pt(5000, 40000), pt(15000, 50000)); ok("two marks", len(E(a)["recipe"]["marks"]) == 2); s2 = save("marked.jpg"); _, q = small(OUT / "marked.jpg"); k = q.shape[1] / W; ok("the block is there", q[int(20500 * k):int(23500 * k), int(20500 * k):int(29500 * k)].max() < 30); print(f"whole image with marks: {s2:.1f} s, peak {peak[0]} MB")
    edit(); press(a, "Resize"); press(a, "50 percent"); s3 = save("half.jpg"); size, q = small(OUT / "half.jpg"); o2 = np.asarray(Image.fromarray(small(f)[1].astype(np.uint8)).resize((q.shape[1], q.shape[0]), Image.BOX)).astype(int); ok("half as large, the same picture", Image.open(OUT / "half.jpg").size == (W // 2, H // 2) and np.abs(q - o2).mean() < 3, np.abs(q - o2).mean()); print(f"shrunk to half: {s3:.1f} s, peak {peak[0]} MB")
    print(f"whole image turned and written: {s:.1f} s, {(OUT / 'turned.jpg').stat().st_size / 1e6:.0f} MB, peak {peak[0]} MB, difference at 1/8 size {d:.2f}"); ok("whole image turned", Image.open(OUT / "turned.jpg").size == (H, W) and d < 2, (Image.open(OUT / "turned.jpg").size, d)); ok("memory stays under 1500 MB", peak[0] < 1500, peak); ok("nothing left over", not list(OUT.glob(".clear*")))
    a.ask("quit"); a.close()
if __name__ == "__main__":
    with Hidden() as h: cold(h, 30); huge(h) if "cold" not in sys.argv else None
    shutil.rmtree(DATA, ignore_errors=True); shutil.rmtree(OUT, ignore_errors=True); print(f"{sum(results)} of {len(results)} passed"); sys.exit(sum(results) != len(results))
