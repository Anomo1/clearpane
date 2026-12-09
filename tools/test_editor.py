"""The photo editor as a person uses it: crop, turn, straighten, light, undo, saving. Prints only failures, numbers and a total."""
import sys, time, shutil, hashlib
sys.path.insert(0, str(__import__("pathlib").Path(__file__).parent))
from harness import *
from test_viewer import ok, results, ctl
from test_panels import key, until, toast, names, shown, KEY
import numpy as np
from PIL import Image, ImageOps, TiffImagePlugin
T, O = ROOT / "testdata", ROOT / "out"; D, DATA = O / "editor", O / "data-editor"
KEY.update(E=0x45, Z=0x5A, Y=0x59, UP=0x26)
def make():
    shutil.rmtree(D, ignore_errors=True); D.mkdir(parents=True); im = Image.open(T / "photo12.jpg").convert("RGB"); e = Image.Exif(); e[0x010F] = "Canon"; e[0x0110] = "Canon EOS R5"; e[0x0112] = 6; x = e.get_ifd(0x8769); x[0x9003] = "2026:12:07 10:11:12"; x[0x829A] = TiffImagePlugin.IFDRational(1, 250); x[0x927C] = b"SECRETMAKERNOTE" * 9; g = e.get_ifd(0x8825); g[1] = "N"; g[2] = (50.0, 51.0, 1.0)
    im.resize((2400, 1800)).rotate(90, expand=True).save(D / "a turned.jpg", quality=93, exif=e)  # shown upright: 2400 x 1800 turned by the tag
    im.resize((1600, 1200)).save(D / "b plain.png"); c = im.resize((800, 600)).convert("RGBA"); c.putalpha(Image.linear_gradient("L").resize((800, 600))); c.save(D / "c clear.png"); im.resize((900, 600)).save(D / "d web.webp", quality=90); im.save(D / "e big.jpg", quality=90)
def E(a): return json.loads(a.ask("edit"))
def ready(a): assert until(lambda: (E(a) or {}).get("ready"), 20), (a.ask("edit"), a.ask("stats"))
def still(a): return until(lambda: (lambda e: e and e["shot"] and e["shot"] == [False, True])(E(a)), 8)
def press(a, name, at=.5):
    e = time.time() + 4; c = None
    while time.time() < e:
        c = ctl(a, name)
        if c and c[4] > 12: break
        a.wheel(-120, a.size()[0] - 100, 400) if c is None or c[4] <= 12 else None; time.sleep(0.05)
    assert c, (name, names(a)); a.click(c[1] + c[3] * at, c[2] + c[4] / 2); time.sleep(0.12); a.stats(); return c
def drag(a, p, q, steps=12):
    a.move(*p); a.down(*p)
    for i in range(1, steps + 1): a.move(p[0] + (q[0] - p[0]) * i / steps, p[1] + (q[1] - p[1]) * i / steps, True); time.sleep(0.008)
    a.up(*q); time.sleep(0.1); a.stats()
def typed(a, name, v): press(a, name); [a.char(c) for c in str(v)]; a.stats(); a.key(13); time.sleep(0.1); a.stats()
def top(a): [a.wheel(120, a.size()[0] - 100, 400) for _ in range(15)]; time.sleep(0.1)
def up(p): return np.asarray(ImageOps.exif_transpose(Image.open(p)).convert("RGB")).astype(int)


def careful(h):
    """What the reviews found: ways to lose a file, its notes or someone's privacy."""
    import subprocess; from PIL import ImageCms
    a = h.app(inst="-care", env={"CLEARPANE_DATA": str(DATA)}); a.ask("mods none"); a.resize(1400, 860)
    def edit(p): a.open(p); shown(a, p.name); key(a, "E"); ready(a)
    def to(p): a.ask(f"editto {p}"); return until(lambda: a.stats()["shown"] == p.name and E(a) is None, 25)
    f = D / "a turned.jpg"; md = hashlib.md5(f.read_bytes()).hexdigest(); edit(f); key(a, "R"); ok("as TIFF", to(D / "n.tif"), a.stats()["toast"]); x = Image.open(D / "n.tif").getexif(); ok("a TIFF keeps date, shutter and place too", x.get(0x110) == "Canon EOS R5" and x.get_ifd(0x8769).get(0x9003) == "2026:12:07 10:11:12" and float(x.get_ifd(0x8769).get(0x829A)) == 1 / 250 and x.get_ifd(0x8825).get(2) == (50.0, 51.0, 1.0), (dict(x), x.get_ifd(0x8769), x.get_ifd(0x8825)))
    edit(D / "n.tif"); key(a, "R"); ok("and from there into a JPG", to(D / "n2.jpg")); x = Image.open(D / "n2.jpg").getexif(); ok("with the date", x.get_ifd(0x8769).get(0x9003) == "2026:12:07 10:11:12", dict(x))
    L = O / "link"; subprocess.run(["cmd", "/c", "rmdir", str(L)], capture_output=True); subprocess.run(["cmd", "/c", "mklink", "/J", str(L), str(D)], capture_output=True); was = f.read_bytes(); edit(f); key(a, "R"); a.ask(f"editto {L / f.name}"); ok("the original under another path is replaced like the original", until(lambda: E(a) is None and f.read_bytes() != was, 20), a.stats()["toast"]); ok("and nothing is left over", not list(D.glob(".clear*")), list(D.glob(".clear*"))); subprocess.run(["cmd", "/c", "rmdir", str(L)], capture_output=True); ok("link is gone, files are not", not L.exists() and f.exists()); f.write_bytes(was); a.open(f)
    edit(D / "e big.jpg"); key(a, "R"); a.ask(f"editto {D / 'w.png'}"); until(lambda: (E(a) or {}).get("saving"), 3); n = E(a); key(a, "R"); m = E(a); ok("no changes while it saves", n and n["saving"] and (m is None or not m["saving"] or m["past"] == n["past"]), (n, m)); until(lambda: E(a) is None, 30)
    Image.fromarray((np.arange(300 * 200, dtype=np.uint16).reshape(200, 300) * 7)).save(D / "deep.png"); g = Image.open(f).resize((300, 200)); g.save(D / "pages.tif", save_all=True, append_images=[g.rotate(180)])
    for n, word in (("deep.png", "8 bits per colour"), ("pages.tif", "other pages")): edit(D / n); key(a, "R"); press(a, "More ways to save"); ok(f"{n}: the menu says what replacing means", any(word in c[0] and c[5] is (n == "deep.png") for c in json.loads(a.ask("controls"))), names(a)); key(a, "ESC"); key(a, "ESC"); press(a, "Discard")
    p3 = ROOT / "out" / "p3.icc"; gr = ImageCms.ImageCmsProfile(ImageCms.createProfile("sRGB")); Image.open(f).convert("RGB").resize((300, 200)).save(D / "icc.png", icc_profile=gr.tobytes()); edit(D / "icc.png"); key(a, "R"); ok("profile", to(D / "icc1.png")); ok("is kept", Image.open(D / "icc1.png").info.get("icc_profile") == gr.tobytes()); edit(D / "icc.png"); key(a, "R"); press(a, "More ways to save"); press(a, "Remove date, place and camera"); ok("stripped", to(D / "icc2.png")); ok("and is not when everything goes", Image.open(D / "icc2.png").info.get("icc_profile") != gr.tobytes() and np.abs(up(D / "icc1.png") - up(D / "icc2.png")).max() <= 2)
    a.ask("quit"); a.close()
def main():
    shutil.rmtree(DATA, ignore_errors=True); make()
    with Hidden() as h:
        a = h.app(inst="-edit", env={"CLEARPANE_DATA": str(DATA)}); a.ask("mods none"); a.resize(1400, 860); f = D / "a turned.jpg"; md = hashlib.md5(f.read_bytes()).hexdigest(); full = up(f); H, W_ = full.shape[:2]; a.open(f); shown(a, f.name)
        t = time.time(); key(a, "E"); ready(a); print(f"editor ready after {(time.time() - t) * 1e3:.0f} ms (2400 x 1800)"); still(a); a.save(O / "ed_crop.png"); e = E(a); ok("starts unchanged", e["size"] == [W_, H] and e["past"] == 0, e["size"])
        # ---- the frame
        x, y, w, hh = e["frame"]; z = a.stats()["zoom"]; drag(a, (x + 2, y + 2), (x + 202, y + 102)); e = E(a); ok("corner", abs(e["size"][0] - (W_ - 200 / z)) <= 3 and abs(e["size"][1] - (H - 100 / z)) <= 3, (e["size"], z)); s1 = e["size"]
        fx, fy, fw, fh = e["frame"]; drag(a, (fx + fw / 2, fy + fh / 2), (fx + fw / 2 - 5000, fy + fh / 2 - 30)); e = E(a); ok("moving stops at the edge and keeps the size", e["size"] == s1 and abs(e["frame"][0] - x) < 2, (e["size"], e["frame"], x)); fx, fy, fw, fh = e["frame"]; drag(a, (fx + fw, fy + fh / 2), (fx + fw - 150, fy + fh / 2)); e = E(a); ok("side", abs(e["size"][0] - (s1[0] - 150 / z)) <= 3 and e["size"][1] == s1[1], e["size"]); ok("three steps", e["past"] == 3, e["past"])
        press(a, "Shape 1:1"); e = E(a); ok("1:1", e["size"][0] == e["size"][1], e["size"]); fx, fy, fw, fh = e["frame"]; drag(a, (fx + fw - 1, fy + fh - 1), (fx + fw - 80, fy + fh - 20)); e = E(a); ok("stays 1:1", abs(e["size"][0] - e["size"][1]) <= 1, e["size"]); press(a, "Shape Free"); typed(a, "Width in pixels", 1000); typed(a, "Height in pixels", "500"); e = E(a); ok("exact size", e["size"] == [1000, 500], e["size"])
        # ---- undo to the start and forward again
        n = e["past"]; a.ask("mods ctrl"); [a.key(KEY["Z"]) for _ in range(n)]; a.stats(); e = E(a); ok("everything back", e["past"] == 0 and e["size"] == [W_, H], e["size"]); [a.key(KEY["Y"]) for _ in range(n)]; a.stats(); a.ask("mods none"); ok("and forward", E(a)["size"] == [1000, 500])
        # ---- saving a plain crop: pixels of the original
        r = E(a)["recipe"]["crop"]; x0, y0 = round(r["x"] - 500 + W_ / 2), round(r["y"] - 250 + H / 2); a.ask(f"editto {D / 'z crop.png'}"); ok("saves and opens the copy", until(lambda: a.stats()["shown"] == "z crop.png" and E(a) is None, 20), a.stats()["toast"]); q = Image.open(D / "z crop.png"); ok("exactly these pixels", q.size == (1000, 500) and np.abs(np.asarray(q.convert("RGB")).astype(int) - full[y0:y0 + 500, x0:x0 + 1000]).max() <= 3, q.size); ok("original untouched", hashlib.md5(f.read_bytes()).hexdigest() == md)
        # ---- turn, mirror, angle, notes
        a.open(f); shown(a, f.name); key(a, "E"); ready(a); key(a, "R"); ok("turned", E(a)["size"] == [H, W_]); press(a, "Mirror sideways"); a.ask(f"editto {D / 'z turn.png'}"); until(lambda: a.stats()["shown"] == "z turn.png", 20); ok("turned and mirrored", np.abs(up(D / "z turn.png") - np.rot90(full, -1)[:, ::-1]).max() <= 3)
        a.open(f); shown(a, f.name); key(a, "E"); ready(a); typed(a, "Angle in degrees", "7,5"); e = E(a); ok("angle typed", e["recipe"]["angle"] == 7.5 and e["size"][0] < W_, (e["recipe"]["angle"], e["size"])); still(a); a.save(O / "ed_angle.png"); a.ask(f"editto {D / 'z angle.jpg'}"); until(lambda: a.stats()["shown"] == "z angle.jpg", 20); im = Image.open(D / "z angle.jpg"); x = im.getexif(); raw = (D / "z angle.jpg").read_bytes(); ok("size as promised", list(im.size) == e["size"], im.size); ok("camera, date and place are kept", x.get(0x110) == "Canon EOS R5" and x.get_ifd(0x8769).get(0x9003) == "2026:12:07 10:11:12" and 2 in x.get_ifd(0x8825) and x.get(0x112, 1) == 1, dict(x)); ok("maker data is not", b"SECRET" not in raw); v = np.asarray(im.convert("RGB")).astype(int); ok("no empty corners", all(v[j, i].sum() > 12 or full.min() == 0 for i in (0, -1) for j in (0, -1)))
        # ---- straighten by itself
        g = Image.new("RGB", (1500, 1000), (190, 180, 170)); pz = g.load()
        for j in range(1000):
            for i in range(1500):
                if i % 200 > 90 and j % 160 > 70: pz[i, j] = (60, 70, 90)
        g.rotate(-4, resample=Image.BICUBIC, expand=False, fillcolor=(190, 180, 170)).crop((150, 120, 1350, 880)).save(D / "f wall.jpg", quality=92); a.open(D / "f wall.jpg"); shown(a, "f wall.jpg"); key(a, "E"); ready(a); press(a, "Straighten automatically"); ok("finds the tilt", abs(E(a)["recipe"]["angle"] + 4) < 0.25, E(a)["recipe"]["angle"]); still(a); a.save(O / "ed_straight.png")
        # ---- light: sliders, typed, auto, compare
        press(a, "Light"); still(a); b0 = a.grab()[300:500, 300:700].mean(); c = press(a, "Exposure", .8); e = E(a); ok("slider", 55 <= e["recipe"]["adjust"][0] <= 65, e["recipe"]["adjust"][0]); still(a); ok("brighter", a.grab()[300:500, 300:700].mean() > b0 + 20); p = e["past"]; a.move(1000, 500); a.key(KEY["SPACE"]) if False else a.post(0x100, 0x20, 1); ok("holding Space shows the original", until(lambda: E(a)["shot"][1] and abs(a.grab()[300:500, 300:700].mean() - b0) < 3)); a.post(0x101, 0x20, 1); ok("letting go goes back", until(lambda: E(a)["shot"][1] and a.grab()[300:500, 300:700].mean() > b0 + 20)); drag(a, (c[1] + c[3] * .8, c[2] + 12), (c[1] + c[3] * .3, c[2] + 12), 30); ok("a drag is one step", E(a)["past"] == p + 1, (E(a)["past"], p)); a.dbl(c[1] + c[3] * .3, c[2] + 12); time.sleep(0.2); ok("a double click puts it back", E(a)["recipe"]["adjust"][0] == 0, E(a)["recipe"]["adjust"][0]); typed(a, "Contrast, number", "-35"); ok("typed", E(a)["recipe"]["adjust"][1] == -35); press(a, "Auto"); ok("auto", any(E(a)["recipe"]["adjust"])); still(a); a.save(O / "ed_light.png")
        press(a, "Curves and histogram"); time.sleep(0.3); c = ctl(a, "Curve"); cw = c[3]; bx = lambda u, v: (c[1] + u * cw, c[2] + cw * .75 * (1 - v)); drag(a, bx(.5, .5), bx(.5, .75)); e = E(a); k_ = e["recipe"]["curves"][0]; ok("curve point", len(k_) == 3 and abs(k_[1][1] - .75) < .04, k_); still(a); a.save(O / "ed_curve.png"); drag(a, bx(.5, .75), (c[1] + cw / 2, c[2] - 60)); ok("dragged out it is gone", len(E(a)["recipe"]["curves"][0]) != 3, E(a)["recipe"]["curves"][0]); top(a)
        # ---- leaving
        key(a, "ESC"); ok("asks once", E(a)["asking"]); a.save(O / "ed_ask.png"); key(a, "ESC"); ok("Esc keeps editing", not E(a)["asking"]); a.open(D / "b plain.png"); ok("another file does not throw changes away", E(a) and E(a)["asking"]); press(a, "Discard"); ok("discard", E(a) is None); a.open(D / "b plain.png"); shown(a, "b plain.png"); key(a, "E"); ready(a); key(a, "ESC"); ok("nothing changed, nothing asked", E(a) is None and a.stats()["visible"])
        # ---- replace: the old one is in the recycle bin, the new one has its name
        b = D / "b plain.png"; old = np.asarray(Image.open(b)); key(a, "E"); ready(a); key(a, "R"); a.ask("editreplace"); ok("replaced", until(lambda: E(a) is None and Image.open(b).size == (1200, 1600), 20), a.stats()["toast"]); ok("with the right pixels", np.array_equal(np.asarray(Image.open(b).convert("RGB")), np.rot90(old, -1))); ok("nothing left over", not list(D.glob(".clear*"))); ok("shows the new one", until(lambda: a.stats()["shown"] == "b plain.png" and not a.stats()["err"]))
        # ---- see-through pictures, filled corners, kinds that cannot be written
        a.open(D / "c clear.png"); shown(a, "c clear.png"); key(a, "E"); ready(a); typed(a, "Angle in degrees", 20); press(a, "Empty corners: Clear"); still(a); a.save(O / "ed_clear.png"); a.ask(f"editto {D / 'z clear.png'}"); until(lambda: a.stats()["shown"] == "z clear.png", 20); q = np.asarray(Image.open(D / "z clear.png")); ok("clear corners", q.shape[2] == 4 and q[0, 0, 3] == 0 and q.shape[1] > 900, q.shape); a.open(D / "d web.webp"); shown(a, "d web.webp"); key(a, "E"); ready(a); key(a, "R"); press(a, "More ways to save"); c = ctl(a, "Replace original"); ok("WebP cannot be replaced, and says so by being grey", c and c[5] is False, c); key(a, "ESC"); a.ask(f"editto {D / 'x.webp'}"); ok("plain words for a kind it cannot write", toast(a, "JPG, PNG or TIFF")); a.ask(f"editto {D / 'z web.tif'}"); until(lambda: a.stats()["shown"] == "z web.tif", 20); ok("TIFF", Image.open(D / "z web.tif").size == (600, 900))
        # ---- how fast does it follow the hand on a 12 megapixel photo
        a.resize(1920, 1080); a.open(D / "e big.jpg"); shown(a, "e big.jpg"); t = time.time(); key(a, "E"); ready(a); print(f"12 megapixels ready after {(time.time() - t) * 1e3:.0f} ms"); press(a, "Light"); ms = []
        for n_, name in (("exposure", "Exposure"), ("shadows", "Shadows"), ("saturation", "Saturation")):
            c = press(a, name, .6); ms = []; a.move(c[1] + c[3] * .6, c[2] + 12); a.down(c[1] + c[3] * .6, c[2] + 12)
            for i in range(60): a.move(c[1] + c[3] * (.6 + .3 * np.sin(i / 8)), c[2] + 12, True); time.sleep(0.016); ms.append(E(a)["ms"])
            a.up(c[1] + c[3] * .6, c[2] + 12); print(f"preview while dragging {n_}: median {np.median(ms):.0f} ms, longest {max(ms):.0f} ms"); ok(f"{n_} follows the hand", np.median(ms) < 33, np.median(ms))
        still(a); print(f"fine preview: {E(a)['ms']:.0f} ms"); a.save(O / "ed_big.png"); a.ask("set theme light"); time.sleep(0.5); still(a); a.save(O / "ed_light_theme.png"); a.ask("set theme dark"); a.resize(700, 520); time.sleep(0.4); still(a); a.save(O / "ed_small.png")
        # ---- stopping a save
        a.ask(f"editto {D / 'z stop.png'}"); until(lambda: E(a) and E(a)["saving"], 3); c = ctl(a, "Cancel"); [a.click(x[1] + 20, x[2] + 10) for x in json.loads(a.ask("controls")) if x[0] == "Cancel" and x[1] < 400]; until(lambda: E(a) is None or not E(a)["saving"], 20); ok("stopped or finished, never half", not list(D.glob(".clear*")) and (not (D / "z stop.png").exists() or Image.open(D / "z stop.png").size), (list(D.glob(".clear*")), E(a) and E(a)["saving"], a.stats()["toast"])); a.ask("quit"); a.close(); careful(h)
        # ---- the plug is pulled while the original is being replaced
        K = O / "data-kill"; shutil.rmtree(K, ignore_errors=True); K.mkdir(); g, p = D / "lost.jpg", D / ".clearpane-00ff.jpg"; shutil.copy(D / "a turned.jpg", p); (K / "replacing.txt").write_text(json.dumps([str(p), str(g)]), encoding="utf-8"); b = h.app(inst="-kill", env={"CLEARPANE_DATA": str(K)}); ok("a power cut in the gap is repaired at the next start", until(lambda: g.exists() and not p.exists() and not (K / "replacing.txt").exists(), 5)); b.ask("quit"); b.close()
        bad = 0
        for i in range(14):
            g = D / f"k{i}.jpg"; shutil.copy(D / "e big.jpg", g); m = hashlib.md5(g.read_bytes()).hexdigest(); b = h.app(g, inst="-kill", env={"CLEARPANE_DATA": str(O / "data-kill")}); b.ask("mods none"); shown(b, g.name); b.key(KEY["E"]); ready(b); b.key(KEY["R"]); b.stats(); b.ask("editreplace"); time.sleep(0.03 + i * 0.035); k.TerminateProcess(b.proc.hp, 1); k.WaitForSingleObject(b.proc.hp, 5000); time.sleep(0.05)
            if g.exists():
                try: im = Image.open(g); im.load(); bad += not (hashlib.md5(g.read_bytes()).hexdigest() == m or im.size == (3000, 4000) or im.size[0] < im.size[1])
                except Exception as x: bad += 1; print("broken", g, x)
            else: ok("gone only when the finished copy lies beside it", any(Image.open(p).size for p in D.glob(".clear*.jpg")), g); b = h.app(inst="-kill", env={"CLEARPANE_DATA": str(O / "data-kill")}); ok("the next start puts it in its place", until(g.exists, 5) and Image.open(g).size == (3000, 4000)); b.ask("quit"); b.close()
            for p in D.glob(".clear*"): p.unlink()
        ok("killed at 14 moments: always a whole picture", bad == 0, bad)
    shutil.rmtree(DATA, ignore_errors=True); shutil.rmtree(O / "data-kill", ignore_errors=True); print(f"{sum(results)} of {len(results)} passed"); sys.exit(sum(results) != len(results))


if __name__ == "__main__": main()
