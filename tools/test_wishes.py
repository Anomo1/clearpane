"""What Anomo found while using 0.4.0: flicker, starting again at the end, facts beside the name, zooming out further, loading, turns that save themselves, replacing. `python tools/test_wishes.py [drive letter without a recycle bin]`"""
import sys, time, shutil, hashlib, subprocess
sys.path.insert(0, str(__import__("pathlib").Path(__file__).parent))
from harness import *
from test_viewer import ok, results, ctl
from test_panels import key, until, toast, shown, KEY
from test_editor import E, press, ready
import numpy as np
from PIL import Image, ImageOps
T, O = ROOT / "testdata", ROOT / "out"; D, DATA = O / "wishes", O / "data-wishes"
def ff(*a): subprocess.run(["ffmpeg", "-v", "error", "-y", *map(str, a)], check=True)
def look(p):
    """The file as another program sees it. While it is being swapped nobody can open it."""
    for _ in range(50):
        try: i = Image.open(p); i.load(); break
        except OSError: time.sleep(.02)
    return np.asarray((lambda i: i if i.mode.startswith("I") else i.convert("RGB"))(ImageOps.exif_transpose(i))).astype(int)
def make():
    shutil.rmtree(D, ignore_errors=True); shutil.rmtree(DATA, ignore_errors=True); D.mkdir(parents=True); ff("-f", "lavfi", "-i", "testsrc2=s=1280x720:r=30:d=31", "-f", "lavfi", "-i", "sine=d=31:r=44100", "-c:v", "libx264", "-g", "30", "-pix_fmt", "yuv420p", "-c:a", "aac", D / "m film.mp4"); ff("-f", "lavfi", "-i", "sine=d=40:r=44100", "-ac", 2, "-c:a", "libmp3lame", "-b:a", "192k", D / "n song.mp3"); ff("-i", D / "m film.mp4", "-c", "copy", D / "o film.ts")
    im = Image.open(T / "photo12.jpg"); im.save(D / "a photo.jpg", quality=92); s = im.resize((800, 600)); s.save(D / "b.png"); s.save(D / "c.bmp"); s.save(D / "d.webp", quality=80); s.save(D / "e.webp", lossless=True); s.save(D / "f.tif"); s.convert("P").save(D / "g.gif"); s.save(D / "h.jpg"); Image.fromarray((np.arange(600 * 800).reshape(600, 800) % 65536).astype(np.uint16)).save(D / "i.png"); shutil.copy(T / "formats" / "o6.heic", D / "j.heic")
def app(h, inst, **env): a = h.app(inst=inst, env={"CLEARPANE_DATA": str(DATA), **env}); a.ask("mods none"); a.ask("saveturns on"); a.resize(1400, 900); return a
def words(a): return [c[0] for c in json.loads(a.ask("controls"))]
def steady(a, what, secs=1.5):
    """Nothing but the playhead may change while it plays: the brightness of every button over many frames."""
    a.move(700, 300); time.sleep(.5); al = []; px = []; t = time.time(); r = next(c for c in json.loads(a.ask("controls")) if c[0] in ("Full screen", "More"))
    while time.time() - t < secs: a.move(700, 300 + len(px) % 2); al.append(a.stats()["alpha"]); g = a.grab(); px.append(g[int(r[2]):int(r[2] + r[4]), int(r[1]):int(r[1] + r[3])].mean()); time.sleep(.005)
    ok(f"{what}: the controls do not flicker", min(al) == 1.0 and max(px) - min(px) < .05, (min(al), max(al), round(max(px) - min(px), 2), len(px)))
def run(h):
    a = app(h, "-wish"); med = lambda: json.loads(a.ask("media")) or {}
    # ---- flicker
    a.open(D / "n song.mp3"); until(lambda: med().get("ready")); steady(a, "song"); a.open(D / "m film.mp4"); shown(a, "m film.mp4"); until(lambda: med()["pos"] > .2); steady(a, "film")
    # ---- the end and again, by mouse on the film, by the button, by the space bar, by a double click
    def end(): c = ctl(a, "Position"); a.click(c[1] + c[3] * .985, c[2] + c[4] / 2); med()["paused"] and key(a, "SPACE"); r = until(lambda: med()["eof"], 8); time.sleep(.6); return r
    def again(what): ok(f"again by {what}", until(lambda: .15 < med()["pos"] < 6 and not med()["eof"] and not med()["paused"], 3), med()); p = med()["pos"]; time.sleep(.5); ok(f"and it really plays ({what})", med()["pos"] > p + .3, (p, med()["pos"]))
    ok("stops at the end", end()); p = med()["pos"]; time.sleep(.5); ok("and stays there", med()["pos"] == p); a.click(700, 300); again("a click"); end(); c = ctl(a, "Play"); ok("the button shows play", bool(c)); c and a.click(c[1] + 15, c[2] + 15); again("the button"); end(); key(a, "SPACE"); again("the space bar"); end(); a.dbl(700, 300); time.sleep(.3); again("a double click"); P = json.loads(a.ask("panels")); P["full"] and a.key(0x46); time.sleep(.3)
    a.open(D / "o film.ts"); ok("a .ts film has its picture", until(lambda: med().get("size", [0])[0] == 1280 and a.stats()["shown"] == "o film.ts", 5), med())
    # ---- facts beside the name
    def line(n): a.open(D / n); shown(a, n) if n[0] not in "n" else until(lambda: med().get("ready")); a.move(700, 300); time.sleep(.6); return next((w for w in words(a) if w.startswith(n)), "")
    w = line("a photo.jpg"); W_, H_ = Image.open(D / "a photo.jpg").size; ok("photo: pixels, bytes, kind", f"{W_} x {H_} px" in w and "MB" in w and "JPEG" in w, w); Window.save(a, O / "wi_photo.png"); w = line("m film.mp4"); ok("film: size, pictures a second, kind, bit rate", "1280 x 720 px" in w and "30 fps" in w and "H264" in w and "bit/s" in w, w); Image.fromarray(Window.grab(a)).save(O / "wi_film.png"); w = line("n song.mp3"); ok("song: kind, hertz, channels, bit rate", "MP3" in w and "44.1 kHz" in w and "stereo" in w and "192 kbit/s" in w or "193 kbit/s" in w, w); a.save(O / "wi_song.png"); a.resize(620, 480); time.sleep(.3); a.move(300, 200); time.sleep(.4); a.save(O / "wi_small.png"); a.resize(1400, 900)
    # ---- smaller than the window
    a.open(D / "a photo.jpg"); shown(a, "a photo.jpg"); f = a.stats()["zoom"]; [a.wheel(-120, 700, 450) for _ in range(5)]; time.sleep(.6); ok("the wheel stops at the whole picture", abs(a.stats()["zoom"] - f) < 1e-9); [a.wheel(-120, 700, 450, keys=8) for _ in range(5)]; time.sleep(.8); s = a.stats(); ok("with Ctrl it goes on", s["zoom"] < f * .7 and abs(s["off"][0] * 2 + W_ * s["zoom"] - 1400 + (1400 - a.size()[0])) < 2, (s["zoom"], f, s["off"])); a.save(O / "wi_far.png"); [a.wheel(120, 700, 450) for _ in range(3)]; time.sleep(.6); ok("and back", a.stats()["zoom"] > s["zoom"]); key(a, "0") if "0" in KEY else a.key(0x30); time.sleep(.6); ok("0 fits it again", abs(a.stats()["zoom"] - f) < 1e-9, a.stats()["zoom"]); steady(a, "photo")
    # ---- turns go into the file
    for n in ("h.jpg", "f.tif", "b.png", "i.png", "c.bmp", "d.webp", "e.webp"):
        b = look(D / n); a.open(D / n); shown(a, n); key(a, "R"); ok(f"{n}: saved by itself", toast(a, "Rotation saved"), a.stats()["toast"]); ok(f"{n}: the file is turned, nothing is lost", until(lambda: np.array_equal(np.rot90(b, -1), look(D / n)), 6), (b.shape, look(D / n).shape)); key(a, "R"); key(a, "R"); ok(f"{n}: and again", until(lambda: np.array_equal(np.rot90(b, -3), look(D / n)), 6)); a.open(D / "a photo.jpg"); shown(a, "a photo.jpg")
    ok("16 bits stay 16 bits", Image.open(D / "i.png").mode in ("I;16", "I"), Image.open(D / "i.png").mode); a.open(D / "j.heic"); r = until(lambda: a.stats()["shown"] == "j.heic", 5)
    if r and not a.stats()["err"]: q = json.loads(a.ask("stats"))["size"]; key(a, "R"); ok("HEIC: saved by itself", toast(a, "Rotation saved"), a.stats()["toast"])
    a.open(D / "g.gif"); shown(a, "g.gif"); key(a, "R"); ok("GIF: remembered, in plain words", toast(a, "remembers"), a.stats()["toast"]); m = hashlib.md5((D / "g.gif").read_bytes()).hexdigest(); ok("nothing left over", not list(D.glob(".clear*")), list(D.glob(".clear*")))
    # ---- saving over the same file
    a.open(D / "h.jpg"); shown(a, "h.jpg"); key(a, "E"); ready(a); key(a, "R"); z = Image.open(D / "h.jpg").size; b = look(D / "h.jpg"); a.ask(f"editto {D / 'h.jpg'}"); ok("saving over itself replaces", until(lambda: E(a) is None and look(D / "h.jpg").shape[:2] == b.shape[1::-1], 15), a.stats()["toast"]); ok("with a word about it", toast(a, "Saved"), a.stats()["toast"])
    a.open(D / "m film.mp4"); shown(a, "m film.mp4"); key(a, "E"); until(lambda: (E(a) or {}).get("film"), 8); time.sleep(.5); c = ctl(a, "Position"); a.click(c[1] + c[3] * .2, c[2] + c[4] / 2); time.sleep(.5); key(a, "O") if "O" in KEY else a.key(0x4F); a.ask(f"editto {D / 'm film.mp4'}"); d = lambda: float(subprocess.run(["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", str(D / "m film.mp4")], capture_output=True, text=True).stdout.strip() or 0); ok("a film too", until(lambda: 4 < d() < 9, 40), (d(), a.stats()["toast"]))
    a.open(D / "i.png"); shown(a, "i.png"); key(a, "E"); ready(a); key(a, "R"); press(a, "More ways to save"); ok("16 bits: may be replaced, and says what that costs", any("8 bits" in w for w in words(a)), words(a)[:8]); key(a, "ESC"); key(a, "ESC"); (E(a) or {}).get("asking") and press(a, "Discard"); a.ask("quit"); a.close()
    a = app(h, "-wish2"); a.open(D / "g.gif"); s = a.wait(lambda s: s["shown"] == "g.gif"); g = a.grab(); ok("GIF: still turned after a new start", s["zoom"] * 800 < 900 and abs(s["off"][0] * 2 + 600 * s["zoom"] - a.size()[0]) < 3, (s["zoom"], s["off"])); ok("and the file was not touched", hashlib.md5((D / "g.gif").read_bytes()).hexdigest() == m); a.ask("quit"); a.close()
    # ---- waiting for a slow drive
    big = Image.open(T / "photo12.jpg"); big.save(D / "p big.png"); a = app(h, "-slow", CLEARPANE_BRAKE="6"); a.open(D / "h.jpg"); shown(a, "h.jpg"); a.open(D / "p big.png"); seen = []; t = time.time(); shot = False
    while time.time() - t < 25 and a.stats()["shown"] != "p big.png":
        w = [x for x in words(a) if x.startswith(("Loading p big", "Waiting", "Making"))]; w and seen.append(w[0])
        if not shot and time.time() - t > 1.6: shot = True; a.save(O / "wi_wait.png")
        time.sleep(.05)
    pc = [int(x.split()[-1][:-1]) for x in seen if x.endswith("%")]; ok("a card says how far it is", len(set(pc)) > 5 and pc == sorted(pc), (seen[:2], pc[:12])); steady(a, "after loading"); a.ask("quit"); a.close()
    # ---- a huge TIFF: never hard bars, always getting better
    f = D / "q huge.tif"; y, x = np.mgrid[0:900, 0:1200]; rng = np.random.default_rng(5); small = (40 + 30 * np.sin(x / 170) * np.cos(y / 140))[..., None] * np.array([.6, .5, 1.0]) + 10
    for _ in range(900): cx, cy, r, v = rng.integers(0, 1200), rng.integers(0, 900), rng.uniform(1, 5), rng.uniform(60, 200); q = slice(max(0, cy - 16), cy + 16), slice(max(0, cx - 16), cx + 16); small[q] += (v * np.exp(-((x[q] - cx) ** 2 + (y[q] - cy) ** 2) / r ** 2))[..., None]
    Image.MAX_IMAGE_PIXELS = None; Image.fromarray((np.asarray(Image.fromarray(small.clip(0, 250).astype(np.uint8)).resize((14400, 10800), Image.BICUBIC)) + rng.integers(0, 5, (10800, 14400, 1), np.uint8)).clip(0, 255).astype(np.uint8)).save(f, compression="tiff_adobe_deflate", tiffinfo={278: 8}); ref = None; a = app(h, "-huge", CLEARPANE_BRAKE="11.7,0.36"); a.open(f); t = time.time(); pics, lines = [], []
    while time.time() - t < 90:
        s = a.stats(); w = [x for x in words(a)]
        if s["shown"] == f.name: pics.append((time.time() - t, a.grab().astype(float))); a.move(700 + len(pics) % 3, 300)
        if s["shown"] == f.name and s["idle"] and s["kept"] >= s["kept_total"]: break
        time.sleep(.15)
    end = pics[-1][1]; o = a.stats()["off"]; z = a.stats()["zoom"]; box = (slice(int(o[1]) + 60, int(o[1] + 10800 * z) - 100), slice(int(o[0]) + 60, int(o[0] + 14400 * z) - 60)); err = [np.abs(p[box] - end[box]).mean() for _, p in pics]; edge = [np.abs(np.diff(p[box].mean(2), axis=0)).mean() / (np.abs(np.diff(end[box].mean(2), axis=0)).mean() + 1e-6) for _, p in pics]; bars = [np.abs(np.diff(p[box].mean(2), axis=1)).mean() / (np.abs(np.diff(p[box].mean(2), axis=0)).mean() + 1e-6) for _, p in pics]
    for i, n in ((0, "1"), (len(pics) // 6, "2"), (len(pics) // 2, "3")): Image.fromarray(pics[i][1].astype(np.uint8)).save(O / f"wi_huge{n}.png")
    print(f"huge TIFF of {f.stat().st_size / 1e6:.0f} MB on a drive like T:: first picture after {pics[0][0]:.1f} s, complete after {pics[-1][0]:.1f} s, {len(pics)} looks, difference to the end {err[0]:.1f} -> {err[len(err) // 3]:.1f} -> {err[-2]:.1f}, up-down against sideways detail at most {max(bars):.2f}"); ok("it only gets better", all(b <= a + 1.2 for a, b in zip(err, err[1:])), [round(e, 1) for e in err]); ok("no vertical bars", max(bars) < 3.0, [round(b, 2) for b in bars[:12]]); a.ask("quit"); a.close()
def turns(h):
    """What the review found: turning again while the last turn is being written, leaving and coming back meanwhile, turned films and GIFs."""
    import random; R = random.Random(5); X = D / "turns"; shutil.rmtree(X, ignore_errors=True); X.mkdir(parents=True); im = Image.open(T / "photo12.jpg").convert("RGB"); im.save(X / "a big.png", compress_level=1); im.resize((1600, 1200)).save(X / "b.bmp"); im.resize((1600, 1200)).save(X / "c.jpg", quality=92); im.resize((1600, 1200)).save(X / "d.webp", lossless=True); [im.resize((900, 600)).save(X / f"z{i}.jpg") for i in range(4)]; shutil.copy(T / "still.mp4", X / "e film.mp4"); im.resize((800, 600)).save(X / "f.gif")
    for mode, env in (("fast drive", {}), ("slow drive", {"CLEARPANE_BRAKE": "40,0.05"})):
        a = app(h, "-turns", **env)
        for n in ("a big.png", "b.bmp", "c.jpg", "d.webp"):
            b = look(X / n); k = 0; a.open(X / n); shown(a, n)
            for _ in range(7 if mode[0] == "f" else 4):
                for _ in range(R.choice((1, 1, 2, 3))): key(a, "R"); k += 1; time.sleep(R.choice((.02, .3, .85, 1.0, 1.4)))
                if R.random() < .6: m = f"z{R.randrange(4)}.jpg"; a.open(X / m); R.random() < .5 and shown(a, m); time.sleep(R.choice((0, .2))); a.open(X / n); shown(a, n); a.wait(lambda s: s["shown"] == n, 20)
            a.open(X / "z0.jpg"); shown(a, "z0.jpg"); good = until(lambda: look(X / n).shape[0] and np.array_equal(look(X / n), np.rot90(b, -k % 4 if n[0] != "q" else 0)), 25); ok(f"{mode}, {n}: {k} turns in any rhythm arrive in the file", good, (b.shape, look(X / n).shape, next((j for j in range(4) if np.array_equal(look(X / n), np.rot90(b, -j))), None), k % 4)); ok(f"{mode}, {n}: the window shows the same", a.open(X / n) is None or a.wait(lambda s: s["shown"] == n, 20) is not None)
        ok(f"{mode}: nothing left over", until(lambda: not list(X.glob(".clear*")), 5), list(X.glob(".clear*"))); a.ask("quit"); a.close()
    a = app(h, "-turns"); f = X / "e film.mp4"; wide = lambda: (lambda g: (g[:, 120].astype(int).max() - g[:, 120].astype(int).min(), a.stats()["zoom"]))(a.grab()); a.open(f); shown(a, f.name); time.sleep(.5); z0 = wide(); [key(a, "R") for _ in range(3)]; time.sleep(.6); z3 = a.grab(); a.open(X / "z0.jpg"); shown(a, "z0.jpg"); a.open(f); shown(a, f.name); time.sleep(.8); z = a.grab(); Image.fromarray(z3).save(O / "wi_turn1.png"); Image.fromarray(z).save(O / "wi_turn2.png"); d = np.abs(z3[200:700, 400:1000].astype(int) - z[200:700, 400:1000]).mean(); ok("film: turned the same way when it is opened again", d < 12, d); a.ask(f"saveto {X / 'copy.mp4'}"); ok("film: copied", toast(a, "Saved as copy.mp4")); a.open(X / "copy.mp4"); shown(a, "copy.mp4"); time.sleep(.8); d = np.abs(z[200:700, 400:1000].astype(int) - a.grab()[200:700, 400:1000]).mean(); ok("film: the copy is turned too", d < 12, d)
    g = look(X / "f.gif"); a.open(X / "f.gif"); shown(a, "f.gif"); key(a, "R"); toast(a, "remembers"); a.ask(f"saveto {X / 'g.png'}"); ok("GIF: a copy is turned", toast(a, "Saved as g.png") and look(X / "g.png").shape[:2] == g.shape[1::-1], a.stats()["toast"]); a.ask("quit"); a.close()
    b = look(X / "d.webp"); a = app(h, "-turns"); a.open(X / "d.webp"); shown(a, "d.webp"); key(a, "R"); a.key(0x2E); ok("turn and delete at once", until(lambda: not (X / "d.webp").exists(), 15)); a.wait(lambda s: "recycle bin" in (s["toast"] or ""), 5); c = ctl(a, "Undo"); a.click(c[1] + c[3] / 2, c[2] + c[4] / 2); ok("undo brings it back turned", until(lambda: (X / "d.webp").exists() and np.array_equal(look(X / "d.webp"), np.rot90(b, -1)), 8))
    # an older file copied over one that was turned just now: its date lies before our turn
    old = X / "z1.jpg"; __import__("os").utime(old, (1e9, 1e9)); a.open(X / "z0.jpg"); shown(a, "z0.jpg"); key(a, "R"); toast(a, "Rotation saved"); a.open(old); shown(a, "z1.jpg"); a.ask(f"saveto {X / 'z0.jpg'}"); toast(a, "Saved as"); a.open(X / "z0.jpg"); s = a.wait(lambda s: s["shown"] == "z0.jpg" and s["idle"], 8); ok("a file with an older date is shown, not read for ever", s and s["shown"] == "z0.jpg"); a.ask("quit"); a.close()
    # JPEG-LS has no place for a note, and stays readable
    subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", str(X / "z2.jpg"), "-c:v", "jpegls", "-f", "image2", "-update", "1", str(X / "l.jls")], check=True); m = hashlib.md5((X / "l.jls").read_bytes()).hexdigest(); a = app(h, "-turns"); a.open(X / "l.jls"); shown(a, "l.jls"); key(a, "R"); ok("JPEG-LS: remembered, file untouched", toast(a, "remembers") and hashlib.md5((X / "l.jls").read_bytes()).hexdigest() == m, a.stats()["toast"]); a.ask("quit"); a.close()
    # the power went out in the middle of a swap, and another drive is missing
    p = X / "c.jpg"; new = p.read_bytes(); p.unlink(); (X / ".clearpane-00.part").write_bytes(new); (X / ".clearpane-00.old").write_bytes(b"old"); DATA.mkdir(exist_ok=True); (DATA / "replacing.txt").write_text(json.dumps([["Q:\\gone\\.clearpane-01.part", "Q:\\gone\\x.jpg"], [str(X / ".clearpane-00.part"), str(p)]]), "utf8"); a = app(h, "-turns"); ok("after a power cut the file is back under its name", until(lambda: p.exists() and p.read_bytes() == new, 5)); ok("the note about the missing drive stays", until(lambda: "gone" in (DATA / "replacing.txt").read_text("utf8") and "-00" not in (DATA / "replacing.txt").read_text("utf8"), 3)); ok("and nothing else is left", until(lambda: not list(X.glob(".clear*")), 5), list(X.glob(".clear*"))); a.ask("quit"); a.close(); shutil.rmtree(X, ignore_errors=True)
def banded(h):
    """A 75 megapixel TIFF in compressed strips is read in bands. It was never shown: building waited for it to be shown."""
    p = D / "banded.tif"; Image.MAX_IMAGE_PIXELS = None; Image.open(T / "photo12.jpg").convert("RGB").resize((10000, 7500)).save(p, compression="tiff_deflate")
    a = app(h, "-banded"); t = time.time(); a.open(p); r = a.wait(lambda s: s["shown"] == p.name, 10); ok("a TIFF in bands is shown", r is not None, a.stats()); print(f"75 MP TIFF in bands shown after {(time.time() - t) * 1e3:.0f} ms"); a.ask("quit"); a.close(); p.unlink()
def nobin(h, drive):
    """A drive like T:, without a recycle bin and without Windows' own file system."""
    N = Path(f"{drive}:/clearpane test"); N.mkdir(exist_ok=True); im = Image.open(T / "photo12.jpg").resize((1200, 900)); im.save(N / "a.jpg", quality=92); im.save(N / "b.png"); a = app(h, "-nobin"); b = look(N / "b.png"); a.open(N / "b.png"); shown(a, "b.png"); key(a, "R"); ok("no bin: a turn saves itself", toast(a, "Rotation saved", 20) and np.array_equal(look(N / "b.png"), np.rot90(b, -1)), a.stats()["toast"]); a.open(N / "a.jpg"); shown(a, "a.jpg"); key(a, "E"); ready(a); key(a, "R"); a.ask("editreplace"); ok("no bin: replace just replaces", until(lambda: E(a) is None and Image.open(N / "a.jpg").size == (900, 1200), 20), a.stats()["toast"]); ok("no bin: nothing left over", until(lambda: not list(N.glob(".clear*")), 5), list(N.glob("*"))); a.ask("quit"); a.close(); shutil.rmtree(N, ignore_errors=True)
if __name__ == "__main__":
    with Hidden() as h:
        if sys.argv[1:] == ["turns"]: turns(h)
        elif sys.argv[1:] == ["banded"]: banded(h)
        elif len(sys.argv) > 1: nobin(h, sys.argv[1])
        else: make(); run(h); turns(h); banded(h)
    print(f"{sum(results)} of {len(results)} passed"); shutil.rmtree(DATA, ignore_errors=True); sys.exit(sum(results) != len(results))
