"""The overview and everything that is done to one or many files: move, copy, rename, convert, delete and taking it back. Also order, subfolders, paste, text and place.
Works on its own copies in out/grid. Prints only failures, times and a total."""
import io, shutil, zipfile
from test_panels import *
from test_viewer import glide, make_many
from PIL import ImageDraw, ImageFont
PARTS = ["look", "files", "convert", "lists", "rest", "fast"]
PART = sys.argv[1] if len(sys.argv) > 1 else "all"
D, DATA, INST = ROOT / "out" / f"grid-{PART}", ROOT / "out" / f"data-grid-{PART}", f"-grid{PART}"
F2, F7, F8, G, ESC, ENTER, DEL, SPACE, RIGHT, DOWN, END, HOME = 0x71, 0x76, 0x77, 0x47, 0x1B, 0x0D, 0x2E, 0x20, 0x27, 0x28, 0x23, 0x24


def key(a, k, ctrl=False):
    a.ask("mods ctrl"); a.key(k); a.stats(); a.ask("mods none"); time.sleep(.1)
def until(f, t=8):
    e = time.time() + t
    while time.time() < e:
        r = f()
        if r: return r
        time.sleep(.03)
    return f()
def grid(a): return json.loads(a.ask("grid"))
def picked(a): return [Path(p).name for p in grid(a)["picked"]]
def files(d): return sorted(p.name for p in d.iterdir() if p.is_file())
def listed(a): return [Path(p).name for p in json.loads(a.ask("windows"))["list"]]
def mods(a, m): a.ask(f"mods {m}")
def spot(a, name): c = until(lambda: ctl(a, name), 3); assert c, (name, names(a)); return (c[1] + c[3] / 2, c[2] + c[4] / 2)
def tick(a, name):
    """The round mark appears below the pointer."""
    time.sleep(.05); x, y = spot(a, name) if ctl(a, name) else spot(a, name + ", selected"); a.move(x, y); time.sleep(.08); a.click(*spot(a, "Select " + name)); time.sleep(.08)
def typed(a, s): a.char(s); time.sleep(.1)
def shot(a, n): Image.fromarray(a.grab()).save(D.parent / f"grid_{n}.png")
def at(a): return (json.loads(a.ask("media")) or {}).get("pos", 0)
def said(a): return a.stats()["toast"]


def make():
    shutil.rmtree(D, ignore_errors=True); shutil.rmtree(DATA, ignore_errors=True); D.mkdir(parents=True); DATA.mkdir(parents=True)
    im = Image.open(T / "photo12.jpg").convert("RGB"); e = Image.Exif()
    e[0x10F] = "Canon"; e[0x110] = "R5"; g = e.get_ifd(0x8825); g[1], g[2], g[3], g[4] = "N", (50.0, 51.0, 1.0), "E", (4.0, 21.0, 6.0)
    for i in range(12):
        c = im.crop((i * 90, i * 50, i * 90 + 2400, i * 50 + 1600)); c.save(D / f"p{i:02}.jpg", quality=88, exif=e, icc_profile=im.info.get("icc_profile"))
    im.crop((0, 0, 900, 1500)).save(D / "p12.png")
    (D / "sub/deep").mkdir(parents=True); (D / "to").mkdir(); [shutil.copy(D / f"p0{i}.jpg", D / f"sub/s{i}.jpg") for i in range(3)]; shutil.copy(D / "p00.jpg", D / "sub/deep/d.jpg")
    t = Image.new("RGB", (1400, 500), "white"); d = ImageDraw.Draw(t); f = ImageFont.truetype("arial.ttf", 64); d.text((60, 60), "Clearpane reads letters", "black", f); d.text((60, 260), "Total 1482 euro", "black", f); (D / "text").mkdir(); t.save(D / "text/words.png")


def start(h, g=True):
    a = h.app(inst=INST, env={"CLEARPANE_DATA": str(DATA)}); a.ask("set order name")
    a.open(D / "p03.jpg"); a.wait(lambda s: "sharp drawn" in s["marks"] and s["count"] == 13)
    if g: a.key(G); until(lambda: grid(a) and grid(a)["made"] >= 13)
    return a


def look(h):
    a = start(h, False)
    # ---- open, look, move about
    a.key(G); ok("G shows every file", until(lambda: grid(a) and grid(a)["made"] >= 13), grid(a)); g = grid(a); ok("begins at the open photo", g["at"] == 3, g); ok("a name for every picture", all(f"p{i:02}.jpg" in names(a) for i in range(8)), names(a)[:30]); shot(a, "open")
    x, y = spot(a, "p05.jpg"); a.move(x, y); time.sleep(.2); im = a.grab(); c = ctl(a, "p05.jpg"); ok("a picture is drawn there", im[int(c[2]) + 20:int(c[2] + c[4]) - 40, int(c[1]) + 20:int(c[1] + c[3]) - 20].std() > 15)
    a.key(RIGHT); a.key(RIGHT); ok("arrows walk", grid(a)["at"] == 5); a.key(DOWN); ok("down goes a row", grid(a)["at"] == min(5 + g["cols"], 12), grid(a)); a.key(END); ok("End", grid(a)["at"] == 12); a.key(HOME); ok("Home", grid(a)["at"] == 0)
    a.key(SPACE); ok("Space chooses", picked(a) == ["p00.jpg"], picked(a)); mods(a, "shift"); a.key(RIGHT); a.key(RIGHT); mods(a, ""); ok("Shift takes a range", picked(a) == ["p00.jpg", "p01.jpg", "p02.jpg"], picked(a))
    a.key(ESC); ok("Esc lets go of the choice first", grid(a) and picked(a) == []); key(a, 0x41, True); ok("Ctrl+A", len(picked(a)) == 13); shot(a, "all"); key(a, 0x41, True); ok("Ctrl+A again lets go", picked(a) == [])
    tick(a, "p04.jpg"); ok("the round mark chooses", picked(a) == ["p04.jpg"], picked(a)); a.click(*spot(a, "p06.jpg")); time.sleep(.1); ok("while choosing a click chooses too", picked(a) == ["p04.jpg", "p06.jpg"], picked(a)); mods(a, "shift"); a.click(*spot(a, "p09.jpg")); time.sleep(.1); mods(a, ""); ok("Shift and click", picked(a) == ["p04.jpg"] + [f"p{i:02}.jpg" for i in range(6, 10)], picked(a)); shot(a, "chosen")
    a.key(ESC); a.move(5, 60); a.click(*spot(a, "p07.jpg")); ok("a click opens", until(lambda: a.stats()["shown"] == "p07.jpg") and grid(a) is None); a.key(ESC); ok("Esc comes back to the overview", until(lambda: grid(a)) and grid(a)["at"] == 7 and grid(a)["made"] >= 13, grid(a)); a.key(ENTER); ok("Enter opens", until(lambda: grid(a) is None) and a.stats()["shown"] == "p07.jpg"); a.key(G)
    n = grid(a)["cols"]; mods(a, "ctrl"); a.wheel(120, 400, 300, 8); a.wheel(120, 400, 300, 8); time.sleep(.4); mods(a, ""); ok("Ctrl and wheel make them larger", grid(a)["cols"] < n, (n, grid(a)["cols"])); r0 = grid(a)["scroll"]; [a.wheel(-120, 400, 300) for _ in range(4)]; ok("the wheel scrolls", until(lambda: grid(a)["scroll"] > r0), grid(a)); ok("larger ones are made anew", until(lambda: grid(a)["waiting"] == 0)); shot(a, "large"); a.ask("set grid 180"); a.key(HOME)
    a.resize(480, 360); time.sleep(.4); shot(a, "narrow"); ok("all buttons fit in the smallest window", all(c[1] >= 0 and c[1] + c[3] <= a.size()[0] + 1 for c in json.loads(a.ask("controls")))); a.resize(1280, 800); time.sleep(.2)
    a.close()


def files_(h):
    # ---- move and take back
    a = start(h); a.key(ESC); a.open(D / "p03.jpg"); a.wait(lambda s: s["shown"] == "p03.jpg"); (D / "to/p03.jpg").write_bytes(b"other"); before = (D / "p03.jpg").read_bytes()
    a.ask(f"carry move {D / 'to'}"); ok("moved, and says so", toast(a, "p03.jpg is in to now"), said(a)); ok("goes on with the next", a.stats()["shown"] == "p04.jpg" or until(lambda: a.stats()["shown"] == "p04.jpg")); ok("nothing is written over", (D / "to/p03.jpg").read_bytes() == b"other" and (D / "to/p03 (2).jpg").read_bytes() == before, files(D / "to"))
    key(a, 0x5A, True); ok("Ctrl+Z brings it back", until(lambda: (D / "p03.jpg").exists() and a.stats()["shown"] == "p03.jpg") and files(D / "to") == ["p03.jpg"], files(D / "to"))
    far = Path("D:/ClearpaneTest/undo"); shutil.rmtree(far, ignore_errors=True); far.mkdir(parents=True); a.ask(f"carry move {far}"); ok("to another drive", until(lambda: files(far) == ["p03.jpg"] and not (D / "p03.jpg").exists())); toast(a, "is in undo now"); key(a, 0x5A, True); ok("and back from there", until(lambda: (D / "p03.jpg").exists() and a.stats()["shown"] == "p03.jpg") and not files(far) and (D / "p03.jpg").read_bytes() == before, said(a)); shutil.rmtree(far); a.ask(f"carry move {D / 'nowhere'}"); ok("a folder that is gone: the photo stays", toast(a, "is not there any more") and until(lambda: a.stats()["shown"] == "p03.jpg"), (said(a), a.stats()["shown"])); a.ask(f"carry move {D / 'to'}"); toast(a, "p03.jpg is in to now"); key(a, 0x5A, True); until(lambda: a.stats()["shown"] == "p03.jpg")
    a.key(F7); ok("F7 knows the folder now", until(lambda: (D / "to/p03 (2).jpg").exists() and not (D / "p03.jpg").exists())); key(a, 0x5A, True); until(lambda: (D / "p03.jpg").exists())
    a.wait(lambda s: s["shown"] == "p03.jpg"); a.key(G); until(lambda: grid(a)); [tick(a, f"p0{i}.jpg") for i in (1, 2, 5)]; a.key(F7); ok("several at once", toast(a, "3 files are in to now") and files(D / "to") == ["p01.jpg", "p02.jpg", "p03.jpg", "p05.jpg"], (said(a), files(D / "to"))); ok("gone from the overview", until(lambda: len(listed(a)) == 10) and grid(a)["picked"] == [], len(listed(a))); key(a, 0x5A, True); ok("all of them come back", toast(a, "3 files are back") and until(lambda: len(listed(a)) == 13), (said(a), len(listed(a)))); ok("the overview stays", grid(a) is not None)
    # ---- copy
    a.key(HOME); a.ask(f"carry copy {D / 'to'}"); ok("copied", toast(a, "p00.jpg is copied to to") and (D / "to/p00.jpg").exists() and (D / "p00.jpg").exists(), said(a)); a.key(F8); ok("F8 again makes a second copy", until(lambda: (D / "to/p00 (2).jpg").exists())); key(a, 0x5A, True); ok("taking a copy back", toast(a, "The copies are in the recycle bin") and not (D / "to/p00 (2).jpg").exists() and (D / "p00.jpg").exists(), said(a))
    a.ask(f"carry copy {D / 'nowhere'}"); ok("a folder that is gone is said", toast(a, "is not there any more"), said(a)); key(a, 0x43, True); ok("Ctrl+C takes the file", until(lambda: (DATA / "clip.files").exists() and "p00.jpg" in (DATA / "clip.files").read_text("utf8")))
    # ---- the list got shorter below the place where choosing began
    a.key(END); a.key(DEL); key(a, 0x5A, True); time.sleep(.3); ok("undo at once waits for the delete", until(lambda: (D / "p12.png").exists() and len(listed(a)) == 13), said(a)); a.key(END); a.key(DEL); until(lambda: len(listed(a)) == 12); a.ask("mods shift"); a.key(0x25); a.stats(); a.ask("mods none"); ok("Shift+arrow after deleting the last one", len(picked(a)) >= 1, picked(a)); said0 = said(a); a.key(ESC); key(a, 0x5A, True); ok("undo right after that", until(lambda: len(listed(a)) == 13), (said0, said(a), len(listed(a)), grid(a) is not None)); a.key(HOME)
    # ---- drag out
    [tick(a, f"p0{i}.jpg") for i in (1, 2)]; x, y = spot(a, "p02.jpg, selected"); a.move(x, y); a.down(x, y); a.move(x + 30, y + 30, True); ok("dragging takes all that is chosen", until(lambda: (DATA / "drag.files").exists() and [Path(p).name for p in (DATA / "drag.files").read_text("utf8").split("\n")] == ["p01.jpg", "p02.jpg"])); a.up(x + 30, y + 30); a.key(ESC)
    # ---- rename
    a.key(HOME); a.key(F2); time.sleep(.2); shot(a, "rename"); ok("rename asks", "Name" in names(a), names(a)); typed(a, "p01"); a.key(ENTER); ok("a name that is taken", toast(a, "There is already a file with this name.") and (D / "p00.jpg").exists(), said(a))
    a.key(F2); typed(a, "a?b"); ok("a forbidden letter is said at once", any("cannot contain" in n for n in names(a)), names(a)); a.key(ESC); ok("Esc ends the question only", grid(a) is not None and (D / "p00.jpg").exists()); a.key(F2); typed(a, "Zo\u00eb \u65e5\u672c"); a.key(ENTER); ok("renamed", until(lambda: (D / "Zo\u00eb \u65e5\u672c.jpg").exists()) and not (D / "p00.jpg").exists(), files(D)); ok("the list knows the new name", until(lambda: "Zo\u00eb \u65e5\u672c.jpg" in listed(a) and "p00.jpg" not in listed(a)), listed(a)); key(a, 0x5A, True); ok("the old name comes back", until(lambda: (D / "p00.jpg").exists() and "p00.jpg" in listed(a)))
    (D / "Trip 02.png").write_bytes((D / "p12.png").read_bytes()); until(lambda: len(listed(a)) == 14); a.key(HOME); names0 = files(D); [tick(a, f"p{i:02}.jpg") for i in range(3)]; a.key(F2); typed(a, "Trip"); shot(a, "rename_many"); a.key(ENTER); ok("many get numbers", toast(a, "3 files are renamed") and {"Trip 1.jpg", "Trip 2.jpg", "Trip 3.jpg"} <= set(files(D)), files(D)); key(a, 0x5A, True); ok("and their old names back", until(lambda: files(D) == names0), files(D)); (D / "Trip 02.png").unlink()
    # ---- delete many
    until(lambda: len(listed(a)) == 13); a.key(ESC); a.key(ESC); a.key(G) if grid(a) is None else None; until(lambda: grid(a)); [tick(a, f"p{i:02}.jpg") for i in range(4)]; a.key(DEL); ok("four in the recycle bin", toast(a, "4 files are in the recycle bin") and not (D / "p02.jpg").exists(), said(a)); key(a, 0x5A, True); ok("four are back", toast(a, "4 files are back", 15) and all((D / f"p{i:02}.jpg").exists() for i in range(4)), said(a)); until(lambda: len(listed(a)) == 13)
    a.close()


def convert(h):
    a = start(h); a.key(HOME); [tick(a, n) for n in ("p01.jpg", "p02.jpg")]; click(a, "Convert or resize"); time.sleep(.2); shot(a, "convert"); click(a, "Kind of file: WebP"); click(a, "Longest side: 1280"); click(a, "Save in: New folder"); click(a, "Convert"); C_ = D / "Converted"; ok("two photos converted", toast(a, "2 photos are converted", 20) and files(C_) == ["p01.webp", "p02.webp"], said(a))
    w = Image.open(C_ / "p01.webp"); ok("size and notes", w.size == (1280, 853) and w.getexif().get(0x110) == "R5" and w.getexif().get_ifd(0x8825), (w.size, dict(w.getexif()))); ref = np.asarray(Image.open(D / "p01.jpg").convert("RGB").resize((1280, 853), Image.LANCZOS)).astype(int); ok("the same picture", np.abs(np.asarray(w.convert("RGB")).astype(int) - ref).mean() < 5, np.abs(np.asarray(w.convert("RGB")).astype(int) - ref).mean())
    a.key(END); click(a, "Convert or resize"); click(a, "Kind of file: JPG"); click(a, "Longest side: Same"); click(a, "Save in: Same folder"); click(a, "Leave out place, date and camera"); click(a, "Convert"); ok("a PNG becomes a JPG beside it", toast(a, "Saved as p12.jpg", 15) and Image.open(D / "p12.jpg").size == (900, 1500), said(a)); (D / "p12.jpg").unlink(); until(lambda: len(listed(a)) == 13)
    a.key(HOME); click(a, "Convert or resize"); click(a, "Convert"); ok("the original is never written over", toast(a, "Saved as p00 (2).jpg", 15), said(a)); j = Image.open(D / "p00 (2).jpg"); j.load(); j.close(); ok("without place and camera", not dict(j.getexif()).get(0x110) and not j.getexif().get_ifd(0x8825), dict(j.getexif())); (D / "p00 (2).jpg").unlink(); until(lambda: len(listed(a)) == 13)
    a.close()


def lists(h):
    # ---- order, subfolders
    a = start(h, False); os.utime(D / "p07.jpg", (2e9, 2e9)); [a.ask("set order newest"), a.open(D / "p02.jpg")]; ok("newest first", until(lambda: listed(a)[0] == "p07.jpg"), listed(a)[:3]); a.ask("set order largest"); a.open(D / "p02.jpg"); big = max((p for p in D.iterdir() if p.is_file()), key=lambda p: p.stat().st_size).name; ok("largest first", until(lambda: listed(a)[0] == big), (listed(a)[:3], big)); a.ask("set order mixed"); a.open(D / "p02.jpg"); time.sleep(.6); m = listed(a); ok("mixed", m != sorted(m)); a.open(D / "p03.jpg"); time.sleep(.5); ok("mixed stays the same mixture", m and listed(a) == m, (m, listed(a))); a.ask("set order name"); a.open(D / "p02.jpg"); ok("by name", until(lambda: listed(a) == sorted(listed(a), key=str.lower)))
    click(a, "More"); time.sleep(.15); shot(a, "more"); click(a, "With subfolders"); ok("subfolders too", until(lambda: {"s0.jpg", "d.jpg", "words.png"} <= set(listed(a))), listed(a)); a.key(G); ok("pictures from all of them", until(lambda: grid(a) and grid(a)["made"] >= 17, 10), grid(a)); shot(a, "tree"); a.key(G); click(a, "More"); click(a, "With subfolders"); ok("and without again", until(lambda: "d.jpg" not in listed(a)))
    a.resize(480, 360); time.sleep(.3); click(a, "More"); time.sleep(.2); shot(a, "more_small"); hh = a.size()[1]; ok("the long menu fits in the smallest window", all(c[2] >= 0 and c[2] + c[4] <= hh for c in json.loads(a.ask("controls")))); a.key(ESC); a.resize(1280, 800); time.sleep(.2)
    # ---- a folder, an archive
    a.open(D / "sub"); ok("a folder opens as an overview", until(lambda: grid(a) is not None and listed(a) == ["s0.jpg", "s1.jpg", "s2.jpg"]), (grid(a) is not None, listed(a)))
    with zipfile.ZipFile(D / "comic.cbz", "w") as z: [z.write(D / f"p0{i}.jpg", f"{i}.jpg") for i in range(3)]
    a.open(D / "comic.cbz"); ok("a comic book opens on its first page", until(lambda: listed(a) == ["0.jpg", "1.jpg", "2.jpg"]) and a.wait(lambda s: s["shown"] == "0.jpg") and grid(a) is None, listed(a)); a.key(DEL); ok("inside an archive nothing is deleted", toast(a, "inside an archive"), said(a)); a.ask(f"carry copy {D / 'to'}"); ok("but copied out", toast(a, "0.jpg is copied") and (D / "to/0.jpg").exists(), said(a)); click(a, "More"); click(a, "Convert or resize"); click(a, "Convert"); ok("converted beside the archive, not in it", until(lambda: (D / "0.jpg").exists() or (D / "Converted/0.jpg").exists()), said(a)); (D / "0.jpg").unlink(missing_ok=True); (D / "comic.cbz").unlink()
    # ---- zoom that stays, paste
    a.open(D / "p01.jpg"); a.wait(lambda s: s["shown"] == "p01.jpg"); a.key(0x4C); a.key(0x31); glide(a); z = json.loads(a.ask("windows"))["stand"]; a.key(RIGHT); a.wait(lambda s: s["shown"] == "p02.jpg"); z2 = json.loads(a.ask("windows"))["stand"]; ok("zoom and place stay for the next photo", max(abs(p - q) for p, q in zip(z, z2)) < .02, (z, z2)); a.key(0x4C)
    (DATA / "paste.files").write_text(f"{D / 'p05.jpg'}\n{D / 'p08.jpg'}\n", "utf8"); key(a, 0x56, True); ok("pasted files open together", until(lambda: listed(a) == ["p05.jpg", "p08.jpg"]), listed(a)); (DATA / "paste.files").unlink(); b = io.BytesIO(); Image.open(D / "p12.png").convert("RGB").save(b, "BMP"); (DATA / "paste.dib").write_bytes(b.getvalue()[14:]); key(a, 0x56, True); ok("a pasted picture opens", until(lambda: a.stats()["shown"].startswith("Pasted 20") and a.stats()["rough"] == 0), a.stats()["shown"])
    a.close()


def rest(h):
    # ---- text and place
    a = start(h, False); a.open(D / "text/words.png"); a.wait(lambda s: s["shown"] == "words.png" and s["rough"] == 0); a.rclick(600, 400); time.sleep(.15); shot(a, "right"); click(a, "Copy the text in it"); t = until(lambda: said(a) not in ("", "Reading the text") and said(a), 20); txt = (DATA / "clip.txt").read_text("utf8") if (DATA / "clip.txt").exists() else ""; ok("text is read", "Clearpane reads letters" in txt and "1482" in txt, (t, txt))
    a.open(D / "p01.jpg"); a.wait(lambda s: s["shown"] == "p01.jpg"); a.key(0x49); ok("the place is in Info", until(lambda: any("50.85028, 4.35167" in n for n in names(a))) and "Show the place on a map" in names(a), names(a)); shot(a, "info"); a.key(0x49)
    # ---- slideshow, settings
    a.ask("set show_mixed true"); a.ask("set show_secs 1"); a.key(0x74); s = set(); t = time.time()
    while time.time() - t < 14 and len(s) < 9: s.add(a.stats()["shown"]); time.sleep(.1)
    ok("a mixed slideshow shows different files", len(s) >= 9, len(s)); a.key(ESC); a.ask("set show_secs 5"); key(a, 0xBC, True); time.sleep(.3); shot(a, "settings"); ok("settings know the slideshow", "Seconds for each photo: 5" in names(a), names(a)); a.key(ESC)
    # ---- films: names change while they play
    shutil.copy(T / "hd.mp4", D / "film.mp4"); a.open(D / "film.mp4"); until(lambda: at(a) > .3); a.key(F2); typed(a, "my film"); a.key(ENTER); ok("a film can be renamed while it plays", until(lambda: (D / "my film.mp4").exists()) and a.stats()["shown"] == "my film.mp4", (said(a), files(D))); p = at(a); time.sleep(.6); ok("and plays on", at(a) != p, a.ask("media")[:300]); a.ask(f"carry move {D / 'to'}"); ok("and moved", toast(a, "my film.mp4 is in to now", 10), said(a))
    # ---- everything goes
    a.open(D / "to/p03.jpg"); time.sleep(.5); a.open(D / "sub/s0.jpg"); until(lambda: len(listed(a)) == 3); a.key(G); until(lambda: grid(a)); key(a, 0x41, True); a.key(DEL); ok("an empty folder leaves an empty window", toast(a, "3 files are in the recycle bin") and grid(a) is None and "Open" in names(a), (said(a), names(a))); shot(a, "empty"); key(a, 0x5A, True); ok("and they come back into it", until(lambda: len(listed(a)) == 3, 12), listed(a)); a.close()


def fast(h):
    """A thousand files: how soon the overview is full, and how smoothly it scrolls."""
    m = make_many(); a = h.app(inst=INST, env={"CLEARPANE_DATA": str(DATA)}); a.ask("set order name"); a.open(m / "pic 1.jpg"); a.wait(lambda s: s["count"] == 1000 and "sharp drawn" in s["marks"]); time.sleep(.5)
    t = time.perf_counter(); a.key(G); until(lambda: grid(a)); u1 = time.perf_counter() - t; a.wait(lambda s: True); until(lambda: grid(a)["waiting"] == 0, 60); print(f"overview of 1000: on screen after {u1 * 1e3:.0f} ms, two screens of pictures after {time.perf_counter() - t:.2f} s")
    t = time.perf_counter(); n = 0
    for _ in range(40): a.wheel(-360, 600, 400); a.ask("grab " + str(ROOT / "out/grab-grid2.raw")); n += 1
    d = (time.perf_counter() - t) / n * 1e3; ok("a frame while scrolling", d < 40, d); print(f"a frame while scrolling, with reading it back: {d:.1f} ms"); s = a.stats(); ok("memory stays small", s["private_mb"] < 700, s["private_mb"]); print("memory", s["private_mb"], "MB")
    # ---- stopping halfway
    c = D / "stop"; c.mkdir(); far = Path("D:/ClearpaneTest/stop"); shutil.rmtree(far, ignore_errors=True); far.mkdir(parents=True); [shutil.copy(p, c / p.name) for p in list(m.iterdir())[:600]]
    a.open(c / sorted(p.name for p in c.iterdir())[0]); a.wait(lambda s: s["count"] == 600); until(lambda: grid(a) is None); a.key(G); until(lambda: grid(a)); key(a, 0x41, True); a.ask(f"carry move {far}"); ok("a long move can be stopped", until(lambda: ctl(a, "Cancel"), 6), said(a)); b = ctl(a, "Cancel"); b and a.click(b[1] + b[3] / 2, b[2] + b[4] / 2)
    ok("stopped, and says so", toast(a, "Stopped after"), said(a)); n1, n2 = len(files(c)), len(files(far)); ok("no file is lost", n1 + n2 == 600 and n1 > 0, (n1, n2)); ok("the rest is on screen", until(lambda: len(listed(a)) == n1 and a.stats()["shown"]), (len(listed(a)), n1, a.stats()["shown"])); key(a, 0x5A, True); ok("and undo brings the others back", until(lambda: len(files(c)) == 600, 40) and not files(far), len(files(c))); a.close(); shutil.rmtree(far)


if __name__ == "__main__":
    if PART == "all":
        # Each part has its own files and its own app, so they run side by side; the one that measures runs alone.
        import subprocess, re
        def go(ps): return [(x, subprocess.Popen([sys.executable, __file__, x], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf8", errors="replace")) for x in ps]
        good = every = 0; bad = False
        for group in (PARTS[:-1], PARTS[-1:]):
            for x, q in go(group):
                out = q.communicate()[0].strip(); m = re.search(r"(\d+) of (\d+) passed$", out); bad |= q.returncode != 0
                if m: good += int(m[1]); every += int(m[2]); out = out[:m.start()].strip()
                if out: print(f"[{x}]", out, flush=True)
        print(f"{good} of {every} passed"); sys.exit(bad)
    make()
    with Hidden() as h: {"look": look, "files": files_, "convert": convert, "lists": lists, "rest": rest, "fast": fast}[PART](h)
    print(f"{sum(results)} of {len(results)} passed"); sys.exit(sum(results) != len(results))
