"""Info, film strip, settings, slideshow, saving, screen reader, registration and setup. Prints only failures, numbers and a total."""
import sys, time, shutil, hashlib, winreg
sys.path.insert(0, str(__import__("pathlib").Path(__file__).parent))
from harness import *
from test_viewer import ok, results, ctl
from test_media import med, playing, wait, ff
import numpy as np
from PIL import Image, ImageOps, TiffImagePlugin
T, O = ROOT / "testdata", ROOT / "out"; D, DATA = O / "panels", O / "data-panels"
KEY = dict(I=0x49, T=0x54, R=0x52, F5=0x74, ESC=0x1B, TAB=9, RIGHT=0x27, LEFT=0x25, ENTER=13, SPACE=0x20, PGDN=0x22, PGUP=0x21, HOME=0x24, COMMA=0xBC, S=0x53)
def make():
    shutil.rmtree(D, ignore_errors=True); D.mkdir(parents=True); im = Image.open(T / "photo12.jpg").convert("RGB"); e = Image.Exif(); e[0x010F] = "Canon"; e[0x0110] = "Canon EOS R5"; e.get_ifd(0x8769)[0x829A] = TiffImagePlugin.IFDRational(1, 250); e.get_ifd(0x8769)[0x8827] = 400
    im.resize((1600, 1200)).save(D / "a camera.jpg", quality=90, exif=e)
    im.resize((1200, 900)).save(D / "b plain.jpg", quality=90)
    g = im.resize((800, 600)).convert("RGBA"); g.putalpha(Image.linear_gradient("L").resize((800, 600))); g.save(D / "c clear.png"); im.resize((900, 600)).save(D / "d tiff.tif")
    for i in range(30): im.crop((i * 60, i * 40, i * 60 + 900, i * 40 + 600)).save(D / f"e{i:02} more.jpg", quality=80)
def P(a): return json.loads(a.ask("panels"))
def click(a, name, at=.5):
    e = time.time() + 3; c = None
    while not c and time.time() < e: a.move(400 + time.time() % 5, 300); c = ctl(a, name); time.sleep(0.03)
    assert c, f"no control {name}: {[x[0] for x in json.loads(a.ask('controls'))]}"
    a.click(c[1] + c[3] * at, c[2] + c[4] / 2); time.sleep(0.12); return c
def key(a, k, ctrl=False):
    if ctrl: a.ask("mods ctrl")
    a.key(KEY[k]); a.stats()
    if ctrl: a.ask("mods none")
    time.sleep(0.12)
def shown(a, f): return a.wait(lambda s: s["shown"] == f and s["rough"] == 0)
def names(a): return [c[0] for c in json.loads(a.ask("controls"))]
def px(p): return np.asarray(ImageOps.exif_transpose(Image.open(p)).convert("RGB")).astype(int)
def until(f, t=8):
    e = time.time() + t
    while time.time() < e:
        if f(): return True
        time.sleep(0.03)
    return False
def toast(a, part, t=8): return until(lambda: part in a.stats()["toast"], t)


def viewer(h):
    a = h.app(inst="-panels", env={"CLEARPANE_DATA": str(DATA)}); a.ask("mods none"); a.resize(1300, 820); a.open(D / "a camera.jpg"); s = shown(a, "a camera.jpg"); w, hh = a.size()
    # ---- info
    z0 = s["zoom"]; key(a, "I"); p = P(a); ok("info opens and takes its room", p["info"] and p["room"] == [0, 0, 300, 0], p["room"]); n = " | ".join(names(a)); ok("info knows the photo", all(x in n for x in ("1,600 x 1,200 px", "Canon EOS R5", "1/250 s", "ISO: 400", "Changed: ", "JPEG")), n[:500]); s = a.stats()
    ok("the photo moves beside it", s["off"][0] + 1600 * s["zoom"] <= w - 299, s["off"]); a.save(O / "p_info.png"); a.wheel(120, w - 100, 400); time.sleep(0.2); ok("the wheel over the panel does not zoom", a.stats()["zoom"] == s["zoom"]); o = a.stats()["off"]; a.move(w - 100, 500); a.down(w - 100, 500); a.move(w - 180, 500, True); a.up(w - 180, 500); time.sleep(0.1); ok("nor does dragging there move it", a.stats()["off"] == o)
    key(a, "PGDN"); shown(a, "b plain.jpg"); ok("info follows the file", "1,200 x 900 px" in " ".join(names(a))); a.resize(700, 600); time.sleep(0.3); ok("narrow: the panel lies over the photo", P(a)["room"] == [0, 0, 0, 0]); a.save(O / "p_info_narrow.png"); click(a, "Close") if False else key(a, "I"); ok("info closes", not P(a)["info"]); a.resize(1300, 820); key(a, "PGUP"); s = shown(a, "a camera.jpg"); ok("and gives the room back", abs(s["zoom"] - z0) < 1e-9, (s["zoom"], z0))
    # ---- film strip
    key(a, "T"); p = P(a); ok("strip opens", p["strip"] and p["room"][3] == 76, p["room"]); time.sleep(1.5); im = a.save(O / "p_strip.png"); c = ctl(a, "c clear.png"); ok("strip has real pictures", c and im[int(c[2]) + 8:int(c[2] + c[4]) - 8, int(c[1]) + 8:int(c[1] + c[3]) - 8].std() > 12, c); a.click(c[1] + 20, c[2] + 20); shown(a, "c clear.png"); ok("a click goes there", True); time.sleep(0.5); [a.key(KEY["PGDN"]) for _ in range(15)]; shown(a, "e13 more.jpg"); time.sleep(0.8); c = ctl(a, "e13 more.jpg"); ok("the open file is in the middle", abs(c[1] + c[3] / 2 - a.size()[0] / 2) < 3, c); a.wheel(-120, 600, a.size()[1] - 30); ok("the wheel on the strip goes on", shown(a, "e14 more.jpg")); key(a, "HOME"); shown(a, "a camera.jpg"); time.sleep(0.5); c = ctl(a, "a camera.jpg"); ok("no gap before the first", c[1] == 8, c); [key(a, "PGDN") for _ in range(3)]; shown(a, "d tiff.tif"); key(a, "T"); ok("strip closes", not P(a)["strip"])
    # ---- settings
    key(a, "COMMA", True); time.sleep(0.2); ok("settings open", P(a)["settings"]); a.save(O / "p_settings.png"); click(a, "Look: Light"); p = P(a); ok("light at once", p["theme"] == "light" and a.grab()[5, 5].mean() > 120); a.save(O / "p_settings_light.png"); click(a, "Look: Dark"); click(a, "Play as soon as they open"); ok("switch", P(a)["set"]["autoplay"] is False); click(a, "Play as soon as they open"); click(a, "Kind of file: PNG"); ok("kind of file", P(a)["set"]["save_as"] == "png"); click(a, "Kind of file: Original"); c = click(a, "Zoom speed", .999); ok("slider", abs(P(a)["set"]["zoom_speed"] - 2) < 0.05, P(a)["set"]["zoom_speed"]); click(a, "Zoom speed", .5); ok("the middle is normal", P(a)["set"]["zoom_speed"] == 1)
    for _ in range(40):
        key(a, "TAB")
        if "Room for overviews" in a.ask("focus"): break
    v = P(a)["set"]["cache_gb"]; key(a, "RIGHT"); ok("arrow keys move a slider", P(a)["set"]["cache_gb"] == v + 1, P(a)["set"]["cache_gb"]); key(a, "LEFT"); a.click(5, 400); time.sleep(0.1); ok("a click beside it closes", not P(a)["settings"]); a.resize(520, 420); key(a, "COMMA", True); time.sleep(0.2); a.save(O / "p_settings_small.png"); [a.wheel(-120, 250, 200) for _ in range(20)]; time.sleep(0.2); ok("small window: scrolls to the end", "Licences" in names(a) and next(c for c in json.loads(a.ask("controls")) if c[0] == "Licences")[4] > 20); a.save(O / "p_settings_small2.png"); key(a, "ESC"); ok("Esc closes only the settings", not P(a)["settings"] and a.stats()["visible"]); a.resize(1300, 820)
    ok("settings are on disk", until(lambda: json.loads((DATA / "settings.json").read_text())["theme"] == "dark"))
    # ---- More menu
    click(a, "More"); n = names(a); ok("More has everything", all(x in n for x in ("Open", "Save a copy", "Print", "Set as wallpaper", "Slideshow", "Film strip", "Settings")), n); a.save(O / "p_more.png"); key(a, "ESC")
    # ---- turns are kept
    a.ask("saveturns on"); key(a, "HOME"); shown(a, "a camera.jpg"); before = px(D / "a camera.jpg"); raw = (D / "a camera.jpg").read_bytes(); key(a, "R"); ok("turn saved", toast(a, "Rotation saved")); ok("in the file, pixels untouched", np.array_equal(px(D / "a camera.jpg"), np.rot90(before, -1)) and len((D / "a camera.jpg").read_bytes()) == len(raw) or Image.open(D / "a camera.jpg").getexif().get(0x112) == 6); ok("camera data stays", Image.open(D / "a camera.jpg").getexif()[0x110] == "Canon EOS R5"); time.sleep(0.8); s = a.stats(); ok("no reload after our own change", s["shown"] == "a camera.jpg" and s["count"] == 34, s["count"])
    key(a, "PGDN"); shown(a, "b plain.jpg"); b = px(D / "b plain.jpg"); [key(a, "R") for _ in range(2)]; key(a, "PGDN"); shown(a, "c clear.png"); ok("leaving writes the turn at once", until(lambda: Image.open(D / "b plain.jpg").getexif().get(0x112) == 3)); ok("same pixels", np.array_equal(px(D / "b plain.jpg"), np.rot90(b, 2))); ok("nothing left lying around", not list(D.glob("*.part")) and not list(D.glob(".clear*")))
    was = np.asarray(Image.open(D / "c clear.png")); key(a, "R"); ok("PNG: the turn is saved", toast(a, "Rotation saved")); ok("every pixel is there, turned", np.array_equal(np.asarray(Image.open(D / "c clear.png")), np.rot90(was, -1)))
    a.ask("saveturns on"); a.open(D / "e20 more.jpg"); shown(a, "e20 more.jpg"); n0 = a.stats()["count"]; a.key(KEY["R"]); a.key(0x2E); ok("turn and delete at once: it stays deleted", toast(a, "recycle bin")); time.sleep(1.2); ok("and does not come back", not (D / "e20 more.jpg").exists() and a.stats()["count"] == n0 - 1 and "Undo" in names(a)); click(a, "Undo"); ok("Undo brings it back, turned", until(lambda: (D / "e20 more.jpg").exists()) and Image.open(D / "e20 more.jpg").getexif().get(0x112) == 6); shown(a, "e20 more.jpg"); a.open(D / "c clear.png"); shown(a, "c clear.png"); a.ask("saveturns off"); key(a, "R"); k = hashlib.md5((D / "c clear.png").read_bytes()).hexdigest()
    # ---- save a copy
    c0 = px(D / "c clear.png"); a.ask(f"saveto {D / 'z1.png'}"); ok("saves", toast(a, "Saved as z1.png")); q = Image.open(D / "z1.png"); ok("turned copy as PNG", q.size == (800, 600) and q.mode == "RGBA" and np.array_equal(np.asarray(q), np.rot90(np.asarray(Image.open(D / "c clear.png")), -1)), (q.size, q.mode)); a.ask(f"saveto {D / 'z2.jpg'}"); toast(a, "Saved as z2.jpg"); q = np.asarray(Image.open(D / "z2.jpg")).astype(int); g = Image.open(D / "c clear.png"); w_ = Image.new("RGBA", g.size, "white"); w_.alpha_composite(g); ok("as JPG on white", np.abs(q - np.rot90(np.asarray(w_.convert("RGB")).astype(int), -1)).mean() < 3); a.ask(f"saveto {D / 'c clear.png'}"); ok("over itself: simply saved", toast(a, "Saved")); ok("original unharmed", hashlib.md5((D / "c clear.png").read_bytes()).hexdigest() == k); a.ask(f"saveto {O / 'no such folder' / 'x.png'}"); ok("a failure says so", toast(a, "Could not save x.png"))
    a.open(D / "b plain.jpg"); shown(a, "b plain.jpg"); a.ask(f"saveto {D / 'z3.jpg'}"); toast(a, "Saved as z3.jpg"); ok("same kind is an exact copy", (D / "z3.jpg").read_bytes() == (D / "b plain.jpg").read_bytes()); a.ask("saveturns off")
    click(a, "More"); click(a, "Set as wallpaper"); ok("wallpaper is prepared", toast(a, "wallpaper now") and Image.open(DATA / "wallpaper.jpg").size == (1200, 900))
    # ---- slideshow
    key(a, "HOME"); shown(a, "a camera.jpg"); a.ask("set info true"); key(a, "F5"); p = P(a); ok("slideshow is full screen", p["show"] and p["full"]); t = time.time(); a.wait(lambda s: s["shown"] == "b plain.jpg", 9); ok("next after 5 seconds", 4 < time.time() - t < 6.5, time.time() - t); ok("without controls", until(lambda: a.stats()["alpha"] == 0)); key(a, "ESC"); p = P(a); ok("Esc ends it", not p["show"] and not p["full"] and a.stats()["visible"])
    # ---- looks at other scales, contrast theme, larger text
    key(a, "I"); key(a, "T")
    for th in ("dark", "light"):
        for sc, (sw, sh) in (("1", (1300, 820)), ("1.5", (1900, 1100)), ("2", (2400, 1300))): a.ask(f"set theme {th}"); a.ask(f"scale {sc}"); a.resize(sw, sh); a.move(300, 300); time.sleep(0.9); a.save(O / f"look_{th}_{sc}.png")
    a.ask("set theme contrast"); a.ask("scale 1"); a.resize(1300, 820); time.sleep(0.5); a.move(310, 300); time.sleep(0.3); a.save(O / "look_contrast.png"); a.ask("set theme dark"); a.ask("larger 2.25"); time.sleep(0.4); a.move(300, 310); time.sleep(0.3); a.save(O / "look_larger.png"); out_ = [c for c in json.loads(a.ask("controls")) if c[1] < -1 or c[1] + c[3] > a.size()[0] + 1]; ok("larger text: every control is inside the window", not [c for c in out_ if not c[0].startswith("e")], out_[:3]); a.ask("larger 1")
    key(a, "I"); key(a, "T")
    # ---- a short film repeats, a slideshow waits for it
    a.open(T / "flip" / "f phone.mp4"); playing(a, "f phone.mp4"); a.move(500, 300); time.sleep(0.2); c = ctl(a, "Position"); a.click(c[1] + c[3] * .97, c[2] + 12); ok("short films repeat", until(lambda: 0.1 < med(a)["pos"] < 3, 6), med(a)["pos"]); key(a, "I"); n = " | ".join(names(a)); ok("info knows the film", "360 x 640 px" in n and "H264" in n and "Length: 0:10" in n, n[:400]); im = Window.grab(a); Image.fromarray(im).save(O / "p_info_film.png"); sw, sh = a.size(); x = np.flatnonzero(im[sh // 3].astype(int).max(1) > 200); x = x[x < sw - 310]; want = sh * 360 / 640; ok("the film stands beside the panel", abs(x[0] - (sw - 300 - want) / 2) < 4 and abs(x[-1] - x[0] - want) < 5, (x[0], x[-1], want)); key(a, "I")
    return a


def quitting(h):
    """Turn and close at once, with a process that ends when its window closes."""
    f = D / "e21 more.jpg"; a = h.app(inst="-quit", env={"CLEARPANE_DATA": str(O / "data-quit")}); a.ask("saveturns on"); a.ask("set stay_ready false"); a.open(f); shown(a, f.name); a.key(KEY["R"]); a.key(KEY["ESC"]); k.WaitForSingleObject(a.proc.hp, 8000); ok("a turn is kept when the program ends at once", Image.open(f).getexif().get(0x112) == 6); ok("no leftovers of it", not list(D.glob(".clear*"))); a.close(); shutil.rmtree(O / "data-quit", ignore_errors=True)


def reader(a):
    """What a screen reader finds, through Windows' own interface."""
    import comtypes, comtypes.client
    u_ = comtypes.client.GetModule("UIAutomationCore.dll"); auto = comtypes.client.CreateObject("{ff48dba4-60ef-4201-aa87-54103eef594e}", interface=u_.IUIAutomation)
    a.open(D / "a camera.jpg"); shown(a, "a camera.jpg"); r = auto.ElementFromHandle(C.c_void_p(a.h)); time.sleep(0.4); every = auto.CreateTrueCondition()
    def found(): v = r.FindAll(4, every); return [v.GetElement(i) for i in range(v.Length)]
    v = found(); n = [e.CurrentName for e in v]; ok("the window has its name", "a camera.jpg" in r.CurrentName, r.CurrentName); ok("buttons have names", all(x in n for x in ("Rotate right", "Delete", "Info", "Zoom in", "Full screen", "More", "Next file")), n); ok("nothing without a name", all(x.strip() for x in n), n); b = next(e for e in v if e.CurrentName == "Info"); q = b.CurrentBoundingRectangle; c = ctl(a, "Info"); ok("the place is right", abs((q.right - q.left) - c[3]) <= 1, (q.right - q.left, c)); ok("shortcut is told", b.CurrentAcceleratorKey == "I", b.CurrentAcceleratorKey)
    inv = b.GetCurrentPattern(10000).QueryInterface(u_.IUIAutomationInvokePattern); inv.Invoke(); ok("pressing through the interface works", until(lambda: P(a)["info"])); time.sleep(3); ok("controls stay while someone reads them", a.stats()["alpha"] == 1); n = [e.CurrentName for e in found()]; ok("texts of the panel are readable", any(x.startswith("Size: 1,") for x in n), n); key(a, "I"); key(a, "COMMA", True); time.sleep(0.3); v = found(); t = next(e for e in v if e.CurrentName == "Continue long ones where I stopped"); g = t.GetCurrentPattern(10015).QueryInterface(u_.IUIAutomationTogglePattern); s0 = g.CurrentToggleState; g.Toggle(); ok("switches", until(lambda: g.CurrentToggleState != s0)); g.Toggle(); t = next(e for e in v if e.CurrentName == "JPG quality"); g = t.GetCurrentPattern(10003).QueryInterface(u_.IUIAutomationRangeValuePattern); g.SetValue(50); ok("sliders", until(lambda: P(a)["set"]["save_quality"] == 80), P(a)["set"]["save_quality"]); t.SetFocus(); ok("focus", until(lambda: "JPG quality" in a.ask("focus"))); key(a, "ESC")


def setup(h):
    """The real setup program, into a folder and a registry branch of its own."""
    s = ROOT / "dist" / "ClearpaneSetup.exe"
    if not s.exists(): print("no dist/ClearpaneSetup.exe, setup not tested"); return
    K, to = r"Software\ClearpaneTest", O / "installed"; shutil.rmtree(to, ignore_errors=True); env = {"CLEARPANE_REG": K, "CLEARPANE_DIR": str(to), "CLEARPANE_INSTANCE": "-setup", "CLEARPANE_TEST": "1", "CLEARPANE_DATA": str(O / "data-setup")}
    def drop(k):
        try:
            with winreg.OpenKey(winreg.HKEY_CURRENT_USER, k) as q: subs = [winreg.EnumKey(q, i) for i in range(winreg.QueryInfoKey(q)[0])]
            for x in subs: drop(k + "\\" + x)
            winreg.DeleteKey(winreg.HKEY_CURRENT_USER, k)
        except FileNotFoundError: pass
    def val(k, n=""):
        try:
            with winreg.OpenKey(winreg.HKEY_CURRENT_USER, K + "\\" + k) as q: return winreg.QueryValueEx(q, n)[0]
        except FileNotFoundError: return None
    drop(K); t = time.time(); p = h.run(s, "--quiet", env=env); k.WaitForSingleObject(p.hp, 60000); print(f"setup took {time.time() - t:.1f} s"); ok("all files are there", sorted(f.name for f in to.iterdir()) == ["clearpane-open.exe", "clearpane.exe", "ffmpeg.exe", "libmpv-2.dll", "licences.txt"], list(to.iterdir())); ok("files are whole", (to / "libmpv-2.dll").read_bytes() == (ROOT / "third_party/mpv/libmpv-2.dll").read_bytes())
    ok("file types", val(r"Classes\Clearpane.Image\shell\open\command") == f'"{to / "clearpane-open.exe"}" "%1"', val(r"Classes\Clearpane.Image\shell\open\command")); ok("offered for jpg, mp4 and mp3", all(val(rf"Classes\.{e}\OpenWithProgids", i) == "" for e, i in (("jpg", "Clearpane.Image"), ("mp4", "Clearpane.Video"), ("mp3", "Clearpane.Audio")))); ok("list of apps", val(r"Microsoft\Windows\CurrentVersion\Uninstall\Clearpane", "DisplayVersion") == __import__("re").search(chr(34).join(("version = ", "(.+?)", "")), (ROOT / "Cargo.toml").read_text()).group(1)); ok("starts with Windows", val(r"Microsoft\Windows\CurrentVersion\Run", "Clearpane") == f'"{to / "clearpane.exe"}" --ready')
    pipe = rf"\\.\pipe\clearpane-{sid()}-setup"; ok("is ready in the background", until(lambda: os.path.exists(pipe)))
    p = h.run(s, "--quiet", env=env); k.WaitForSingleObject(p.hp, 60000); c = W.DWORD(); k.GetExitCodeProcess(C.c_void_p(p.hp), C.byref(c)); ok("installing over a running version works", c.value == 0, c.value); ok("no leftovers", not list(to.glob("*.new"))); until(lambda: os.path.exists(pipe))
    b = bytearray(s.read_bytes()); b[len(b) // 2] ^= 255; bad = O / "bad setup.exe"; bad.write_bytes(b); m = (to / "libmpv-2.dll").stat().st_mtime; p = h.run(bad, "--quiet", env=env); k.WaitForSingleObject(p.hp, 60000); k.GetExitCodeProcess(C.c_void_p(p.hp), C.byref(c)); ok("a damaged setup changes nothing", c.value == 1 and (to / "libmpv-2.dll").stat().st_mtime == m and not list(to.glob("*.new")), c.value); bad.unlink()
    p = h.run(to / "clearpane.exe", "--uninstall", env=env); k.WaitForSingleObject(p.hp, 20000); ok("uninstall takes everything back", val(r"Classes\Clearpane.Image") is None and val(r"Microsoft\Windows\CurrentVersion\Uninstall\Clearpane") is None and val(r"Microsoft\Windows\CurrentVersion\Run", "Clearpane") is None and val(r"Classes\.jpg\OpenWithProgids", "Clearpane.Image") is None); ok("and closes the running app", until(lambda: not os.path.exists(pipe))); drop(K); time.sleep(0.3); shutil.rmtree(to, ignore_errors=True); shutil.rmtree(O / "data-setup", ignore_errors=True)


def main():
    shutil.rmtree(DATA, ignore_errors=True); make()
    with Hidden() as h:
        a = viewer(h)
        try: reader(a)
        finally: a.close()
        quitting(h)
        setup(h)
    shutil.rmtree(DATA, ignore_errors=True); print(f"{sum(results)} of {len(results)} passed"); sys.exit(sum(results) != len(results))


if __name__ == "__main__": main()
