"""The photo viewer as a person uses it, on an invisible desktop. Prints only failures and a total."""
import sys, time, json, shutil, os
sys.path.insert(0, str(__import__("pathlib").Path(__file__).parent))
from harness import *
import numpy as np
from PIL import Image, ImageOps
Image.MAX_IMAGE_PIXELS = None
T, O = ROOT / "testdata", ROOT / "out"
results = []
def ok(name, cond, info=""):
    results.append(bool(cond))
    if not cond: print("FAIL", name, info, flush=True)

def make_many():
    d = T / "many"
    if d.exists() and len(list(d.iterdir())) == 1000: return d
    shutil.rmtree(d, ignore_errors=True); d.mkdir()
    base = Image.open(T / "photo12.jpg"); uniq = []
    rng = np.random.default_rng(1)
    for i in range(25):
        x, y = rng.integers(0, 900), rng.integers(0, 700); im = base.crop((x, y, x + 3000, y + 2000))
        im.paste((i * 10, 255 - i * 10, 128), (0, 0, 400, 400))
        kind = ["jpg"] * 15 + ["png"] * 5 + ["webp"] * 3 + ["jpg2", "gif"]
        k = kind[i]; f = T / f"_u{i}.{k.strip(chr(50))}"
        if k == "jpg": im.save(f, quality=90)
        elif k == "jpg2": im.save(f, quality=85, progressive=True)
        elif k == "png": im.resize((1500, 1000)).save(f)
        elif k == "webp": im.resize((1500, 1000)).save(f, quality=80)
        else: im.resize((600, 400)).convert("P").save(f, save_all=True, append_images=[im.resize((600, 400)).rotate(a).convert("P") for a in (90, 180)], duration=80)
        uniq.append(f)
    for n in range(1000): u_ = uniq[(n * 7) % 25]; os.link(u_, d / f"pic {n + 1}{u_.suffix}")
    for f in uniq: f.unlink()
    return d

def glide(a, done=lambda s: s["zoom"] == s["target"]): return a.wait(done, 10)
def frames(a): return json.loads(a.ask("log"))
def ctl(a, name):
    for c in json.loads(a.ask("controls")):
        if c[0] == name: return c
    return None
def press(a, name):
    a.move(a.size()[0] // 2 + 3, 300); time.sleep(0.15); c = ctl(a, name); assert c, name
    a.click(c[1] + c[3] / 2, c[2] + c[4] / 2); time.sleep(0.12)

def main():
    many = make_many()
    with Hidden() as h:
        a = h.app()
        s = a.stats(); ok("idle memory", s["working_mb"] < 60, s["working_mb"])
        # ---- pictures arrive and are exact at 100%
        a.open(T / "photo12.jpg"); s = a.wait(lambda s: "sharp drawn" in s["marks"]); w, hh = a.size()
        a.key(0x31); glide(a); a.wait(lambda s: s["idle"], 10); a.ask("set theme dark")
        s = a.stats(); g_ = a.grab(); gh, gw = g_.shape[:2]
        ref = np.asarray(Image.open(T / "photo12.jpg").convert("RGB")); ox, oy = s["off"]
        ok("whole pixels at 100%", ox == int(ox) and oy == int(oy) and s["zoom"] == 1, s)
        part = slice(140, gh - 140), slice(80, gw - 80)
        r = ref[-int(oy):, -int(ox):][:gh, :gw]
        ok("100% equals the reference decode", (r[part] == g_[part]).all(), np.abs(r[part].astype(int) - g_[part]).max())
        # ---- movement
        a.key(0x30); glide(a); z0 = a.stats()["zoom"]
        for d, n in [(120, 4), (30, 16), (1, 480)]:
            for _ in range(n): a.wheel(d, 700, 400)
            s = glide(a); ok(f"zoom for delta {d}", abs(s["zoom"] / z0 / 1.25 ** 4 - 1) < 1e-3, s["zoom"] / z0); a.key(0x30); glide(a)
        for _ in range(6): a.wheel(120, 700, 400)
        s = glide(a); a.ask("clearlog"); z = s["zoom"]; p0 = [(700 - s["off"][0]) / z, (400 - s["off"][1]) / z]
        for _ in range(3): a.wheel(120, 700, 400); time.sleep(0.03)
        glide(a); L = frames(a); drift = max(max(abs(f[4] + p0[0] * f[3] - 700), abs(f[5] + p0[1] * f[3] - 400)) for f in L)
        ok("anchor stays", drift < 0.5, drift); ok("glides", len(L) > 8 and all(b[3] >= a_[3] - 1e-9 for a_, b in zip(L, L[1:])), len(L))
        s = a.stats(); a.wheel(120, 700, 400, horizontal=True); time.sleep(0.2); ok("sideways wheel does not zoom", a.stats()["zoom"] == s["zoom"])
        s = a.stats(); a.move(600, 400); a.down(600, 400)
        for i in range(1, 11): a.move(600 - 8 * i, 400 - 5 * i, True); time.sleep(0.01)
        time.sleep(0.1); t = a.stats(); ok("drag sticks to the pointer", abs(t["off"][0] - s["off"][0] + 80) < 0.01 and abs(t["off"][1] - s["off"][1] + 50) < 0.01, (s["off"], t["off"])); a.up(520, 350)
        a.key(0x30); glide(a); a.dbl(700, 400); s = glide(a); ok("double click to 100%", s["zoom"] == 1); time.sleep(0.6); a.dbl(700, 400); s = glide(a); ok("and back to fit", s["fitted"])
        # ---- every format shows something, whatever its name says
        for f in sorted((T / "formats").iterdir()):
            a.open(f); s = a.wait(lambda s: "sharp drawn" in s["marks"] or "error drawn" in s["marks"], 10)
            bad = f.name in ("empty.jpg", "text.jpg"); ok(f"opens {f.name}", bool(s["err"]) == bad, s["err"])
            if f.name.startswith("cut"): ok("damaged part is announced", s["damaged"])
            if f.name.startswith("anim"): ok(f"{f.name} moves", a.wait(lambda s: s["anim"], 3))
            if f.name == "text.jpg": time.sleep(0.2); a.save(O / "err.png")
        # ---- orientation: the same corner colour must be at the same place for all eight
        im = Image.new("RGB", (900, 600), (40, 40, 40)); im.paste((255, 0, 0), (0, 0, 300, 200)); od = T / "orient"; od.mkdir(exist_ok=True)
        for o in range(1, 9):
            e = Image.Exif(); e[274] = o
            inv = {1: None, 2: 0, 3: 3, 4: 1, 5: 5, 6: 2, 7: 6, 8: 4}[o]; (im if inv is None else im.transpose(inv)).save(od / f"{o}.png", exif=e.tobytes())
            a.open(od / f"{o}.png"); s = a.wait(lambda s: "sharp drawn" in s["marks"] and s["idle"]); x, y = s["off"]; g1 = a.grab()
            ok(f"orientation {o}", tuple(g1[int(y) + 60, int(x) + 250]) == (255, 0, 0) and tuple(g1[int(y) + 500, int(x) + 250]) == (40, 40, 40), (s["off"], g1[int(y) + 60, int(x) + 250]))
        # ---- colour profile
        from PIL import ImageCms
        import subprocess
        pr = subprocess.run([str(ROOT / "target/release/examples/icc.exe")], capture_output=True).stdout
        Image.new("RGB", (800, 600), (200, 100, 100)).save(T / "p3.png", icc_profile=pr); a.open(T / "p3.png"); a.wait(lambda s: "sharp drawn" in s["marks"]); time.sleep(0.1); c = a.grab()[300, 700]
        ok("P3 photo is converted", abs(int(c[0]) - 215) <= 3 and abs(int(c[1]) - 94) <= 4, c)
        # ---- next and previous
        a.open(many / "pic 1.jpg"); s = a.wait(lambda s: s["count"] == 1000 and s["idle"]); time.sleep(0.8)
        names = []
        for _ in range(12): a.key(0x27); s = a.wait(lambda s: s["cur"] == s["shown"], 5, 0.002); names.append(s["shown"])
        ok("order like Explorer", [n.split(".")[0] for n in names] == [f"pic {i}" for i in range(2, 14)], names)
        lat = []
        for _ in range(30):
            time.sleep(0.25); a.ask("clearlog"); t = time.perf_counter(); a.key(0x27); want = a.stats()["idx"]
            while True:
                s = a.stats()
                if s["cur"] == s["shown"] and s["idx"] >= want: break
            lat.append((time.perf_counter() - t) * 1e3)
        ok("next is immediate when preloaded", np.median(lat) < 25, np.round(lat, 1)); print("next file, median ms", round(float(np.median(lat)), 1), "max", round(max(lat), 1))
        # ---- hold the arrow key through everything
        a.key(0x24); time.sleep(0.5); m0 = a.stats()["private_mb"]; t0 = time.time(); worst = 0; peak = 0
        for i in range(1000):
            a.post(0x100, 0x27, 1 | (1 << 30 if i else 0)); time.sleep(0.028)
            if i % 5 == 0: t = time.perf_counter(); s = a.stats(); worst = max(worst, time.perf_counter() - t); peak = max(peak, s["private_mb"]);
        a.post(0x101, 0x27, 0xC0000001); s = a.wait(lambda s: s["idx"] == 999 and s["shown"] == s["cur"], 10)
        ok("never freezes", worst < 0.1, worst); ok("ends at the last file", s["idx"] == 999)
        time.sleep(1); m1 = a.stats()["private_mb"]; a.key(0x24); time.sleep(0.5)
        for i in range(1000): a.post(0x100, 0x27, 1 | 1 << 30); time.sleep(0.012)
        a.wait(lambda s: s["idx"] == 999 and s["idle"], 20); time.sleep(1); m2 = a.stats()["private_mb"]
        ok("no leak", m2 < m1 + 60, (m0, m1, m2)); print(f"1000 files: longest answer {worst * 1e3:.0f} ms, memory {m0} -> {m1} -> {m2} MB, peak {peak}")
        # ---- delete with undo, on our own copy
        dd = T / "del"; shutil.rmtree(dd, ignore_errors=True); dd.mkdir()
        for i in range(3): shutil.copy(T / "formats/o1.jpg", dd / f"d{i}.jpg")
        a.open(dd / "d1.jpg"); a.wait(lambda s: s["count"] == 3 and s["shown"] == "d1.jpg"); a.key(0x2E); s = a.wait(lambda s: s["toast"], 10)
        ok("deleted", not (dd / "d1.jpg").exists() and s["shown"] == "d2.jpg" and s["count"] == 2, s["toast"]); time.sleep(0.3); a.save(O / "undo.png")
        press(a, "Undo"); s = a.wait(lambda s: s["shown"] == "d1.jpg", 10); ok("undo brings it back", (dd / "d1.jpg").exists() and (dd / "d1.jpg").read_bytes() == (dd / "d0.jpg").read_bytes())
        # ---- changes from outside
        shutil.copy(T / "orient/1.png", dd / "d1.jpg"); time.sleep(1); s = a.wait(lambda s: s["idle"] and s["shown"] == "d1.jpg", 5); time.sleep(0.2); g1 = a.grab(); ok("shows the new version of a changed file", (g1 == (255, 0, 0)).all(-1).sum() > 20000)
        (dd / "d9.jpg").write_bytes((dd / "d0.jpg").read_bytes()); ok("notices new files", a.wait(lambda s: s["count"] == 4, 5))
        a.open(dd / "nothing.jpg"); s = a.wait(lambda s: s["err"], 5); ok("missing file", "Gone" in s["err"]); time.sleep(0.2); a.save(O / "gone.png")
        # ---- right click: position and colour, also in a turned picture
        for f, o in (("photo12.jpg", 1), ("orient/6.png", 6)):
            a.ask("mods none"); a.open(T / f); n = Path(f).name; a.wait(lambda s: s["shown"] == n and s["idle"]); ref = np.asarray(ImageOps.exif_transpose(Image.open(T / f)).convert("RGB")); s = a.stats(); z = s["zoom"]; X, Y = a.size()[0] // 2 + 31, a.size()[1] // 2 - 22; ix, iy = int((X - s["off"][0]) / z), int((Y - s["off"][1]) / z)
            clip = O / "data-test/clip.txt"; get = lambda: (time.sleep(0.15), clip.read_text("utf8"))[1]; a.rclick(X, Y); time.sleep(0.4); a.save(O / f"menu{o}.png"); c = ctl(a, "Copy position"); a.click(c[1] + 20, c[2] + 9); off = int(np.ceil(0.5 / z)) if z < 1 else 0
            want = f'"{T / f}" at x={ix}, y={iy}{f", +/- {off} px" if off > 1 else ""} (image is {ref.shape[1]} x {ref.shape[0]} px, counted from the top left)'; t = get(); ok("copy position", t == want, (t, want)); a.rclick(X, Y); time.sleep(0.3); c = ctl(a, "Copy colour"); a.click(c[1] + 20, c[2] + 9); ok("copy colour", get() == "#%02x%02x%02x" % tuple(ref[iy, ix]), (get(), ref[iy, ix]))
            a.move(X, Y); clip.unlink(); a.ask("mods ctrl+shift"); a.key(0x43); ok("Ctrl+Shift+C", get() == want); a.ask("mods none")
        a.post(0xA4, 2, a._screen(600, 20)); a.post(0xA5, 2, a._screen(600, 20)); time.sleep(0.2); ok("right click in the top strip", ctl(a, "Copy position") or ctl(a, "Open")); a.key(0x1B)
        # ---- found in review: GIF again, minimised window, maximise, tooltip
        a.open(T / "formats/anim.gif"); a.wait(lambda s: s["anim"], 3); a.key(0x27); a.wait(lambda s: s["shown"] != "anim.gif"); a.key(0x25); a.wait(lambda s: s["shown"] == "anim.gif"); ok("GIF moves again when you come back", a.wait(lambda s: s["anim"], 3))
        u.ShowWindow(W.HWND(a.h), 6); time.sleep(0.3); a.open(T / "orient/1.png"); s = a.wait(lambda s: s["shown"] == "1.png", 3); ok("opening a file restores a minimised window", not u.IsIconic(W.HWND(a.h)))
        s0 = a.stats()["size"]; press(a, "Maximise") if False else a.ask("do Maximize"); time.sleep(0.4); s1 = a.stats()["size"]; a.ask("do Maximize"); time.sleep(0.4); s2 = a.stats()["size"]; ok("maximise keeps our frame", s1 == [u.GetSystemMetrics(0), s1[1]] and s1[1] >= u.GetSystemMetrics(1) - 60 and s2 == s0, (s0, s1, s2))
        a.move(700, 300); time.sleep(0.2); c = ctl(a, "Delete"); a.move(c[1] + 9, c[2] + 9); time.sleep(0.9); ok("tooltip appears by itself", a.stats()["tip"]); a.save(O / "tip.png")
        # ---- controls
        a.open(T / "photo12.jpg"); a.wait(lambda s: "sharp drawn" in s["marks"]); a.move(500, 500); ok("controls visible", a.wait(lambda s: s["alpha"] == 1, 1)); a.save(O / "controls.png"); time.sleep(2.4); ok("controls fade", a.stats()["alpha"] == 0, a.stats()["alpha"]); a.save(O / "idle.png")
        press(a, "More"); a.save(O / "menu.png"); ok("menu", ctl(a, "Copy path")); press(a, "Copy path"); time.sleep(0.2); ok("copy path", "photo12.jpg" in (ROOT / "out/data-test/clip.txt").read_text(encoding="utf8"))
        press(a, "Rotate right"); time.sleep(0.3); a.save(O / "rot.png")
        for theme, sc in [("dark", 1.5), ("light", 1.0), ("light", 2.0)]: a.ask(f"set theme {theme}"); a.ask(f"scale {sc}"); a.move(510, 500 + sc); time.sleep(0.35); a.save(O / f"controls_{theme}_{sc}.png")
        a.ask("scale 1"); a.ask("set theme dark"); a.ask("lose"); time.sleep(0.6); s = a.wait(lambda s: s["idle"], 5); g1 = a.grab(); ok("survives a driver reset", g1.std() > 20)
        a.key(0x1B); time.sleep(0.4); s = a.stats(); ok("Esc closes to the background", not s["visible"]); print("hidden: private", s["private_mb"], "working", s["working_mb"]); a.close()
    print(f"{sum(results)} of {len(results)} passed"); return sum(results) != len(results)

if __name__ == "__main__": sys.exit(main())
