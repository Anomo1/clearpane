"""Every screen in every language: nothing may be cut off, and names of files stay as they are. `python tools/test_lang.py [language]`, all of them side by side without one.
Set CLEARPANE_LANGLOG to a file and run any other suite to collect texts that have no translation yet."""
import shutil, subprocess
from test_panels import *
LANGS = ["es", "fr", "de", "nl", "pt", "zh", "ja", "ru"]
ROWS = [l.split("¦") for l in (ROOT / "crates/app/lang/strings.txt").read_text("utf8").splitlines() if l]


def run(h, code):
    col = LANGS.index(code) + 1; T_ = {r[0]: r[col] for r in ROWS}; t = lambda s: T_[s]
    D = ROOT / "out" / f"lang-{code}"; shutil.rmtree(D, ignore_errors=True); (D / "Video").mkdir(parents=True); O = ROOT / "out" / "lang"; O.mkdir(exist_ok=True)
    for i in range(6): shutil.copy(T / "photo12.jpg", D / "Video" / f"Open {i}.jpg")
    shutil.copy(T / "still.mp4", D / "v.mp4") if (T / "still.mp4").exists() else subprocess.run([str(ROOT / "third_party/ffmpeg/ffmpeg.exe"), "-y", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc=s=640x360:d=8", "-f", "lavfi", "-i", "sine=d=8", "-shortest", "-pix_fmt", "yuv420p", str(D / "v.mp4")])
    a = h.app(inst=f"-lang{code}", env={"CLEARPANE_LANG": code, "CLEARPANE_DATA": str(D / "data")}); cut = {}
    def screen(n, shoot=True):
        time.sleep(.35); a.stats(); im = a.grab(); c = json.loads(a.ask("cut"))
        if shoot: Image.fromarray(im).save(O / f"{code}_{n}.png")
        if c: cut[n] = c
    def go(name): r = until_(lambda: ctl(a, t(name))); ok(f"{code}: there is {name}", r, sorted(names(a))[:40]); r and a.click(r[1] + r[3] / 2, r[2] + r[4] / 2); time.sleep(.2)
    screen("empty"); ok(f"{code}: the empty window speaks it", ctl(a, t("Open")), names(a))
    a.open(D / "Video" / "Open 0.jpg"); a.wait(lambda s: "sharp drawn" in s["marks"]); screen("photo")
    go("More"); screen("more"); a.key(0x1B)
    a.key(0x49); screen("info"); a.key(0x49)
    a.key(0x47); time.sleep(.5); ok(f"{code}: names stay", any(n.startswith("Open 0.jpg") for n in names(a)), names(a)); a.ask("mods ctrl"); a.key(0x41); a.stats(); a.ask("mods none"); screen("overview")
    a.key(0x71); screen("rename", 0); a.key(0x1B); go("Convert or resize"); screen("convert"); a.key(0x1B); a.key(0x1B); a.key(0x1B)
    a.ask("mods ctrl"); a.key(0xBC); a.stats(); a.ask("mods none"); screen("settings"); a.wheel(-3000, 500, 450); screen("settings2"); a.key(0x1B)
    go("Edit"); a.wait(lambda s: s, 5); time.sleep(.6); screen("crop")
    for n in ("tool Light", "tool Filters", "tool Markup", "tool Retouch", "tool Resize"):
        if n in T_: go(n); screen("ed_" + n.split()[-1])
    a.key(0x1B); time.sleep(.3)
    a.open(D / "v.mp4"); time.sleep(1.2); screen("film"); a.key(0x45); time.sleep(1.0); screen("cut")
    for n in ("tool Speed, sound", "tool Save as"): go(n); screen("cut_" + n.split()[1].strip(","))
    a.close(); ok(f"{code}: nothing is cut off", not cut, cut)


def until_(f, s=4):
    e = time.time() + s
    while time.time() < e:
        r = f()
        if r: return r
        time.sleep(.05)


if __name__ == "__main__":
    if len(sys.argv) > 1:
        with Hidden() as h: run(h, sys.argv[1])
        print(f"{sum(results)} of {len(results)} passed"); sys.exit(sum(results) != len(results))
    ps = [subprocess.Popen([sys.executable, "-X", "utf8", __file__, l], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf8") for l in LANGS[:4]]; out = [p.communicate()[0] for p in ps]
    ps = [subprocess.Popen([sys.executable, "-X", "utf8", __file__, l], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf8") for l in LANGS[4:]]; out += [p.communicate()[0] for p in ps]
    print("\n".join(o.strip() for o in out))
