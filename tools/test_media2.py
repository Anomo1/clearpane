"""What the review of the player found: flipping fast, upright phone films, leftovers of the film before, a reset graphics card."""
import sys, time, shutil
sys.path.insert(0, str(__import__("pathlib").Path(__file__).parent))
from harness import *
from test_viewer import ok, results
from test_media import ff, med, wait, playing, real, DATA
import numpy as np
F = ROOT / "testdata" / "flip"; F.mkdir(exist_ok=True)


def make():
    if not (F / "a one.mp4").exists(): ff("-f", "lavfi", "-i", "testsrc2=s=640x360:r=25:d=10", "-f", "lavfi", "-i", "sine=f=440:d=10", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac", F / "a one.mp4"); shutil.copy(F / "a one.mp4", F / "c two.mp4"); shutil.copy(F / "a one.mp4", F / "e three.mp4")
    (F / "b broken.mp4").write_bytes(b"\0\0\0\x18ftypmp42" + bytes(range(256)) * 40); shutil.copy(F / "b broken.mp4", F / "d broken.mp4")
    if not (F / "f phone.mp4").exists():
        # Stored lying down: red on the left, blue on the right. Shown upright, one of them is at the top.
        ff("-f", "lavfi", "-i", "color=red:s=320x360:r=25:d=10", "-f", "lavfi", "-i", "color=blue:s=320x360:r=25:d=10", "-filter_complex", "hstack", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", F / "flat.mp4")
        ff("-display_rotation", "90", "-i", F / "flat.mp4", "-c", "copy", F / "f phone.mp4"); (F / "flat.mp4").unlink()


def main():
    make()
    with Hidden() as h:
        a = h.app(inst="-media"); a.ask("mods none"); a.resize(1000, 700)
        # ---- good files are never blamed for the broken one before them
        blamed = sound = late = 0
        a.open(F / "a one.mp4"); playing(a, "a one.mp4")
        for i in range(60):
            a.key(0x22); time.sleep((i % 12) * 0.004); a.key(0x22); t = "c two.mp4" if i % 2 == 0 else "e three.mp4"
            try: m = playing(a, t); blamed += a.stats()["err"] != ""; sound += m["audio"]; late += m["dur"] < 9
            except TimeoutError: blamed += 1
            if i % 2: a.open(F / "a one.mp4"); time.sleep((i % 7) * 0.003)
        ok("60 times past a broken film: never blamed, never sound, always a length", not (blamed or sound or late), (blamed, sound, late))
        # ---- upright film
        a.open(F / "f phone.mp4"); m = playing(a, "f phone.mp4"); time.sleep(0.4); ok("an upright film is upright", m["size"] == [360, 640], m["size"]); im = real(a); mid = im[:, im.shape[1] // 2].astype(int)
        top, low = mid[im.shape[0] // 4], mid[im.shape[0] * 3 // 5]; ok("its halves are above each other", abs(top[0] - low[0]) > 150 and abs(top[2] - low[2]) > 150, (top, low)); w = (np.abs(im[200].astype(int) - [16, 17, 18]).sum(1) > 60).sum(); ok("and fills the height", abs(w - 700 * 360 / 640) < 25, w)
        a.move(500, 600); time.sleep(0.2); c = next(x for x in json.loads(a.ask("controls")) if x[0] == "Position"); a.move(c[1] + c[3] * .5, c[2] + 12); wait(a, lambda m: m["pics"] > 0); time.sleep(0.3); a.save(ROOT / "out" / "phone_hover.png")
        a.key(0x52); time.sleep(0.4); z = a.stats()["zoom"]; im = real(a); ok("turning it once more lies it down", abs(z - min(a.size()[0] / 640, a.size()[1] / 360)) < 0.01, z)
        # ---- no leftovers of the zoom before
        a.open(F / "a one.mp4"); playing(a, "a one.mp4"); a.key(0x20); time.sleep(0.3); clean = real(a); a.open(F / "c two.mp4"); playing(a, "c two.mp4"); [a.wheel(120, 500, 300, 8) for _ in range(6)]; time.sleep(0.5); a.move(500, 300); a.down(500, 300); [a.move(500 - 20 * i, 300 - 8 * i, True) for i in range(12)]; a.up(260, 200); time.sleep(0.5)
        a.open(F / "e three.mp4"); playing(a, "e three.mp4"); time.sleep(0.4); im = real(a); side = lambda x: (x[2:40].astype(int).sum(2) > 80).any(), ; edge = lambda x: np.flatnonzero((np.abs(x[:, 500].astype(int) - [16, 17, 18]).sum(1) > 60)); e, g = edge(im), edge(clean); ok("the next film is centred", abs(e[0] - g[0]) < 12 and abs(e[-1] - g[-1]) < 12, (e[0], e[-1], g[0], g[-1]))
        # ---- fine wheels
        v = med(a)["volume"]; [a.wheel(-6, 500, 300) for _ in range(40)]; time.sleep(0.2); ok("a fine wheel changes the volume", abs(med(a)["volume"] - (v - 10)) < 0.2, (v, med(a)["volume"]))
        # ---- a reset graphics card
        time.sleep(0.5); p = med(a)["pos"]; a.ask("lose"); m = wait(a, lambda m: m["ready"] and m["attached"]); time.sleep(0.4); m = med(a); ok("goes on after a reset", p - 0.3 < m["pos"] < p + 4 and not m["paused"], (p, m["pos"])); im = real(a); ok("with its picture", im[300:400, 400:600].std() > 10, im[300:400, 400:600].std())
        a.post(0x10); time.sleep(0.5); m = med(a); ok("closed", m["file"] is None); a.close()
    shutil.rmtree(DATA, ignore_errors=True); print(f"{sum(results)} of {len(results)} passed"); sys.exit(sum(results) != len(results))


if __name__ == "__main__": main()
