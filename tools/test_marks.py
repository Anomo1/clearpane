"""Filters, markup, retouch, resize and perspective as a person uses them. Prints only failures, numbers and a total."""
import sys, time, shutil, io
sys.path.insert(0, str(__import__("pathlib").Path(__file__).parent))
from harness import *
from test_viewer import ok, results, ctl
from test_panels import key, until, toast, names, shown, KEY
from test_editor import E, still, press, drag, typed, ready, up, T, O
import numpy as np
from PIL import Image, ImageDraw, ImageFont
D, DATA = O / "marks", O / "data-marks"; W, H = 1600, 1000
KEY.update(DEL=0x2E, ENTER=0x0D, LEFT=0x25)
def make():
    shutil.rmtree(D, ignore_errors=True); D.mkdir(parents=True); shutil.rmtree(DATA, ignore_errors=True)
    y, x = np.mgrid[0:H, 0:W]; g = np.stack([120 + 60 * x / W, 130 + 50 * y / H, 150 - 40 * x / W], 2) + np.random.default_rng(1).normal(0, 2, (H, W, 1)); g = np.clip(g, 0, 255).astype(np.uint8); Image.fromarray(g).save(D / "plain.png")
    im = Image.fromarray(g); d = ImageDraw.Draw(im); f = ImageFont.truetype("arial.ttf", 44); d.text((600, 480), "SECRET 4711 0815", fill=(10, 10, 10), font=f); d.ellipse((300, 300, 324, 324), fill=(20, 15, 10)); d.ellipse((1100, 300, 1140, 340), fill=(200, 40, 45)); d.rectangle((900, 700, 960, 760), fill=(10, 190, 60)); im.save(D / "work.jpg", quality=96, exif=Image.Exif())
    Image.open(T / "photo12.jpg").save(D / "photo.jpg", quality=92)
def run(h):
    a = h.app(inst="-marks", env={"CLEARPANE_DATA": str(DATA)}); a.ask("mods none"); a.resize(1400, 860)
    def edit(n, tool=None):
        if E(a): key(a, "ESC"); (E(a) or {}).get("asking") and press(a, "Discard")
        a.open(D / n); shown(a, n); key(a, "E"); ready(a); tool and press(a, tool); still(a)
    def to(n): a.ask(f"editto {D / n}"); r = until(lambda: a.stats()["shown"] == n and E(a) is None, 25); ok(f"{n} saved", r, a.stats()["toast"]); return up(D / n) if r else np.zeros((H, W, 3), int)
    def at(x, y): s = a.stats(); return s["off"][0] + x * s["zoom"], s["off"][1] + y * s["zoom"]
    M = lambda: E(a)["recipe"]["marks"]
    # ---- filters
    edit("photo.jpg", "Filters"); ok("eleven small versions", until(lambda: E(a)["looks"] == 11, 5), E(a)["looks"]); time.sleep(.2); a.save(O / "mk_filters.png"); b0 = a.grab()[200:600, 200:800].astype(int); press(a, "Filter Mono"); still(a); g = a.grab()[200:600, 200:800].astype(int); ok("no colour left", np.abs(g[..., 0] - g[..., 2]).max() < 12, np.abs(g[..., 0] - g[..., 2]).max()); press(a, "Strength", .5); ok("half", abs(E(a)["recipe"]["filter"][1] - 50) < 3, E(a)["recipe"]["filter"]); press(a, "Filter None"); ok("none again", E(a)["recipe"]["filter"] == [0, 100.0]); still(a); ok("as before", np.abs(a.grab()[200:600, 200:800].astype(int) - b0).max() < 4)
    # ---- every kind of mark
    edit("plain.png", "Markup"); n = 0
    for name, p, q in (("Pen", (100, 100), (300, 160)), ("Highlighter", (100, 250), (400, 250)), ("Arrow", (500, 100), (700, 250)), ("Line", (500, 300), (700, 330)), ("Rectangle", (800, 100), (1000, 250)), ("Ellipse", (1100, 100), (1300, 250)), ("Solid block", (100, 400), (300, 500)), ("Blur", (400, 400), (600, 500))):
        press(a, name); drag(a, at(*p), at(*q)); n += 1; m = M(); ok(f"{name} is there", len(m) == n and E(a)["past"] == n, (len(m), E(a)["past"])); x = [k for k in m[-1]["pts"]]; ok(f"{name} is in its place", abs(x[0][0] - p[0]) < 4 and abs(x[0][1] - p[1]) < 4, x[:1])
    press(a, "Numbered steps"); [a.click(*at(x, 700)) or time.sleep(.1) for x in (200, 320, 440)]; a.stats(); n += 3; ok("three numbers", [k["kind"] for k in M()[-3:]] == ["Number"] * 3 and len(M()) == n, len(M()))
    press(a, "Text"); a.click(*at(700, 700)); time.sleep(.1); a.stats(); ok("typing", E(a)["typing"]); a.char("Grüße"); a.key(KEY["ENTER"]); a.char("zwei"); a.stats(); ok("two lines", M()[-1]["text"] == "Grüße\nzwei", M()[-1]["text"]); time.sleep(.2); a.save(O / "mk_text.png"); key(a, "ESC"); ok("done, not left", E(a) and not E(a)["typing"] and not E(a)["asking"]); n += 1; ok("one step for all the typing", E(a)["past"] == n, (E(a)["past"], n)); key(a, "ESC"); a.click(*at(1400, 900)); a.stats(); ok("an empty text leaves nothing", E(a)["typing"]); a.click(*at(1200, 600)); a.stats(); ok("gone", len(M()) == n and E(a)["past"] == n, (len(M()), E(a)["past"], n)); still(a); a.save(O / "mk_all.png")
    # ---- choose, move, change, delete
    press(a, "Arrow"); a.click(*at(800, 170)); a.stats(); ok("a click chooses the rectangle", E(a)["sel"] == 4, E(a)["sel"]); r0 = M()[4]["pts"]; drag(a, at(800, 170), at(850, 190)); r1 = M()[4]["pts"]; ok("moved", abs(r1[0][0] - r0[0][0] - 50) < 2 and abs(r1[2][1] - r0[2][1] - 20) < 2, (r0, r1)); hs = E(a)["handles"]; drag(a, hs[2], (hs[2][0] + 40, hs[2][1] + 30)); r2 = M()[4]["pts"]; z = a.stats()["zoom"]; ok("a corner moves, the other stays", abs(r2[2][0] - r1[2][0] - 40 / z) < 2 and abs(r2[0][0] - r1[0][0]) < .01, (r1, r2)); press(a, "Blue"); ok("blue", M()[4]["color"] == [0x2F, 0x7B, 0xF6]); press(a, "Thickness", .5); ok("thicker", M()[4]["width"] > 15, M()[4]["width"]); still(a); a.save(O / "mk_selected.png"); key(a, "DEL"); ok("deleted", len(M()) == n - 1 and E(a)["sel"] is None); a.ask("mods ctrl"); a.key(KEY["Z"]); a.ask("mods none"); ok("and back", len(M()) == n and M()[4]["color"] == [0x2F, 0x7B, 0xF6])
    a.ask("mods shift"); press(a, "Line"); drag(a, at(1100, 400), at(1300, 412)); ok("Shift makes it level", abs(M()[-1]["pts"][0][1] - M()[-1]["pts"][1][1]) < .01, M()[-1]["pts"]); a.ask("mods none")
    # ---- marks stay where they belong
    keep = M(); press(a, "Crop"); key(a, "R"); still(a); ok("turning changes no mark", M() == keep); a.save(O / "mk_turned.png"); v = to("all.png"); ok("turned size", v.shape[:2] == (W, H), v.shape); v = np.rot90(v, 1); b = up(D / "plain.png"); d = np.abs(v - b).max(2)
    ok("solid block is solid", np.abs(v[405:495, 105:295] - [20, 20, 22]).max() <= 2, v[450, 200]); ok("red arrow", v[175, 600][0] > 200 and v[175, 600][1] < 80, v[175, 600]); ok("highlighter lets through", 100 < v[250, 250][0] <= 200 and v[250, 250][2] < 60, v[250, 250]); ok("blur is smooth", np.abs(np.diff(v[420:480, 420:580].astype(int), axis=1)).max() <= 2); ok("nothing anywhere else", d[560:640].max() == 0 and d[:, 1420:].max() == 0, (d[560:640].max(), d[:, 1420:].max()))
    # ---- hiding is real: nothing of it in the file, also not in its small preview
    for kind, solid in (("Solid block", True), ("Blur", False)):
        edit("work.jpg", "Markup"); press(a, kind); drag(a, at(580, 465), at(1030, 545)); still(a); a.save(O / f"mk_hide_{solid}.png"); n = f"hide{solid}.jpg"; v = to(n)[475:535, 590:1020]; ok(f"{kind}: no letter left", v.std(axis=1).max() < (2 if solid else 14) and v.min() > (5 if solid else 60), (v.std(axis=1).max(), v.min())); raw = (D / n).read_bytes(); i = raw.find(b"\xff\xd8", 4)
        if i > 0: t = np.asarray(Image.open(io.BytesIO(raw[i:])).convert("RGB")).astype(int); k = t.shape[1] / W; q = t[int(480 * k):int(530 * k), int(600 * k):int(1010 * k)]; ok(f"{kind}: not in the preview either", q.std() < 12, q.std())
    edit("work.jpg", "Markup"); press(a, "Solid block"); drag(a, at(580, 465), at(1030, 545)); press(a, "Blur"); drag(a, at(500, 400), at(1100, 620)); still(a); v = to("both.png")[475:535, 590:1020]; ok("a blur over a block shows nothing of what is below", np.abs(np.diff(v, axis=1)).max() < 6, np.abs(np.diff(v, axis=1)).max())
    # ---- repairs
    edit("work.jpg", "Retouch"); clean = up(D / "plain.png"); time.sleep(.1); a.move(*at(312, 312)); time.sleep(.1); a.save(O / "mk_retouch.png"); press(a, "Brush", .12); a.click(*at(312, 312)); time.sleep(.2); a.stats(); ok("one repair", len(E(a)["recipe"]["fixes"]) == 1); press(a, "Repair: Red eye"); press(a, "Brush", .25); a.click(*at(1120, 320)); a.stats(); press(a, "Repair: Copy"); press(a, "Brush", .1); a.click(*at(930, 730)); a.stats(); ok("source", E(a)["from"] is not None); drag(a, at(400, 800), at(410, 800), 4); time.sleep(.2); still(a); a.move(*at(500, 800)); time.sleep(.1); a.save(O / "mk_clone.png"); ok("three repairs", len(E(a)["recipe"]["fixes"]) == 3, len(E(a)["recipe"]["fixes"])); v = to("fixed.png"); d = np.abs(v - clean)[285:340, 285:340].max(); ok("the spot is gone", d < 30, d); ok("the eye is dark", v[320, 1120].max() < 60, v[320, 1120]); ok("the green square appeared", v[800, 400][1] > 170 and v[800, 400][0] < 40, v[800, 400]); ok("and is still where it was", v[730, 930][1] > 170)
    # ---- size
    edit("photo.jpg", "Resize"); a.save(O / "mk_size.png"); full = E(a)["size"]; typed(a, "New width", 1000); ok("width", E(a)["size"] == [1000, round(full[1] * 1000 / full[0])], E(a)["size"]); press(a, "50 percent"); ok("half", E(a)["size"] == [full[0] // 2, full[1] // 2], E(a)["size"]); typed(a, "Percent", 10); v = to("tenth.png"); ok("a tenth", v.shape[1] == round(full[0] / 10), v.shape); w = np.asarray(Image.open(D / "photo.jpg").convert("RGB").resize((v.shape[1], v.shape[0]), Image.LANCZOS)).astype(int); ok("like a good resize", np.abs(v - w).mean() < 2.5, np.abs(v - w).mean())
    for mb in (1, .2): edit("photo.jpg", "Resize"); typed(a, "Own limit in MB", mb); t = time.time(); to(f"under{mb}.jpg"); s = (D / f"under{mb}.jpg").stat().st_size; print(f"under {mb} MB: {s / 1e6:.3f} MB, {Image.open(D / f'under{mb}.jpg').size}, {time.time() - t:.1f} s"); ok("fits and uses the room", mb * 5e5 < s <= mb * 1e6, s)
    edit("plain.png", "Resize"); press(a, "At most 1 MB"); press(a, "More ways to save"); c = ctl(a, "Replace original"); ok("a PNG cannot be replaced by a JPG", c and c[5] is False, c); key(a, "ESC")
    # ---- perspective, moving the picture with the middle button
    edit("photo.jpg"); press(a, "Perspective, up and down", .8); e = E(a); ok("tilted", e["recipe"]["tilt"][1] > 40 and e["size"][0] < full[0], (e["recipe"]["tilt"], e["size"])); still(a); a.save(O / "mk_tilt.png"); v = to("tilt.png"); ok("no empty corners", all(v[j, i].sum() > 0 for i in (0, -1) for j in (0, -1)))
    edit("photo.jpg", "Markup"); [a.wheel(120, 500, 400) for _ in range(8)]; time.sleep(.6); o = a.stats()["off"]; a.move(500, 400); a.post(0x207, 16, a._l(500, 400)); [a.move(500 - i * 10, 400) for i in range(9)]; a.post(0x208, 0, a._l(420, 400)); time.sleep(.4); ok("the middle button moves, nothing is drawn", a.stats()["off"][0] < o[0] - 60 and not M(), (o, a.stats()["off"]))
    # ---- how fast does drawing follow
    a.resize(1920, 1080); time.sleep(.3); press(a, "Pen"); ms = []; a.move(400, 400); a.down(400, 400)
    for i in range(120): a.move(400 + i * 5, 400 + 120 * np.sin(i / 9), True); time.sleep(.012); ms.append(E(a)["ms"])
    a.up(1000, 400); print(f"drawing with the pen: median {np.median(ms):.0f} ms, longest {max(ms[10:]):.0f} ms"); ok("the pen follows", np.median(ms) < 20, np.median(ms))
    a.ask("set theme light"); time.sleep(.5); a.save(O / "mk_light.png"); press(a, "Filters"); time.sleep(.5); a.ask("set theme dark"); a.resize(700, 520); time.sleep(.4); press(a, "Markup"); time.sleep(.2); a.save(O / "mk_small.png"); key(a, "ESC"); press(a, "Discard"); a.ask("quit"); a.close()
if __name__ == "__main__":
    make()
    with Hidden() as h: run(h)
    shutil.rmtree(DATA, ignore_errors=True); print(f"{sum(results)} of {len(results)} passed"); sys.exit(sum(results) != len(results))
