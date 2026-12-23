"""Several windows at once, on an invisible desktop, opened by the real launcher like Explorer does it. Prints only failures, times and a total.
It ends every test copy of Clearpane before and after, so never run it beside another suite."""
import shutil, zipfile
from harness import *
from test_viewer import ok, results
import numpy as np
from PIL import Image
T, D = ROOT / "testdata", ROOT / "out" / "windows"
INST, DATA = "-win", ROOT / "out" / "data-windows"
ENV = {"CLEARPANE_INSTANCE": INST, "CLEARPANE_TEST": "1", "CLEARPANE_WINDOWS": "1", "CLEARPANE_DATA": str(DATA)}
OPEN = EXE.with_name("clearpane-open.exe")
u.GetWindowTextW.argtypes = [W.HWND, W.LPWSTR, C.c_int]; u.GetClassNameW.argtypes = [W.HWND, W.LPWSTR, C.c_int]
u.GetWindowLongPtrW.argtypes, u.GetWindowLongPtrW.restype = [W.HWND, C.c_int], C.c_ssize_t


def ask(line):
    for _ in range(60):
        try: f = open(rf"\\.\pipe\clearpane-{SID}{INST}", "r+b", buffering=0); break
        except OSError: time.sleep(0.01)
    else: return None
    with f:
        f.write(line.encode() + b"\n"); out = b""
        while not out.endswith(b"\n"):
            b = f.read(65536)
            if not b: return None
            out += b
        return out.decode("utf8").rstrip("\n")

def title(w): b = C.create_unicode_buffer(500); u.GetWindowTextW(w.h, b, 500); return b.value.replace(" - Clearpane", "")
def rect(w): r = W.RECT(); u.GetWindowRect(w.h, C.byref(r)); return r.left, r.top, r.right, r.bottom
def pid(w): p = W.DWORD(); u.GetWindowThreadProcessId(w.h, C.byref(p)); return p.value
def kill(p): h = k.OpenProcess(1, False, p); k.TerminateProcess(h, 1); k.CloseHandle(h)
def all_(h, visible=True):
    out = []
    for w in h.windows(visible=visible):
        b = C.create_unicode_buffer(99); u.GetClassNameW(w.h, b, 99)
        if b.value == "Clearpane" + INST: out.append(w)
    return out
def until(f, t=8):
    e = time.time() + t
    while time.time() < e:
        r = f()
        if r: return r
        time.sleep(0.01)
    return f()
def names(h): return sorted(title(w) for w in all_(h))
def launch(h, *f, exe=OPEN): return h.run(exe, *f, env=ENV)
def owner():
    for _ in range(8):
        r = ask("windows")
        if r: return json.loads(r)
        time.sleep(0.02)
def spare(h): return until(lambda: (lambda o: o and o["owner"] and o["pid"] not in [pid(w) for w in all_(h)])(owner()), 20)
def done(h):
    ask("quit"); ok("quit ends every window and the hidden one", until(lambda: not all_(h, False), 6), names(h))


def main():
    shutil.rmtree(D, ignore_errors=True); shutil.rmtree(DATA, ignore_errors=True); D.mkdir(parents=True); DATA.mkdir(parents=True)
    im = Image.open(T / "photo12.jpg").convert("RGB")
    for i in range(14): im.crop((i * 90, i * 50, i * 90 + 2400, i * 50 + 1800)).save(D / f"p{i:02}.jpg", quality=88)
    (D / "sub/deep").mkdir(parents=True)
    for i in range(3): shutil.copy(D / f"p0{i}.jpg", D / f"sub/s{i}.jpg"); shutil.copy(D / f"p0{i}.jpg", D / f"sub/deep/d{i}.jpg")
    with Hidden() as h:
        # ---- what Anomo saw: a second file must not take the place of the first
        launch(h, D / "p00.jpg"); ok("first file opens", until(lambda: names(h) == ["p00.jpg"]), names(h))
        ok("a hidden one gets ready for the next", spare(h)); t = time.perf_counter()
        launch(h, D / "p01.jpg"); ok("second file has a window of its own", until(lambda: names(h) == ["p00.jpg", "p01.jpg"]), names(h)); print(f"second window after {(time.perf_counter() - t) * 1e3:.0f} ms")
        a, b = all_(h); ok("two processes", pid(a) != pid(b)); ok("the second does not lie exactly on the first", max(abs(rect(a)[0] - rect(b)[0]), abs(rect(a)[1] - rect(b)[1])) >= 16, (rect(a), rect(b)))
        time.sleep(0.8); [ok(f"{title(w)} shows a picture", w.grab().std() > 20) for w in all_(h)]
        launch(h, D / "p00.jpg"); time.sleep(0.7); ok("a file that is open already gets no third window", names(h) == ["p00.jpg", "p01.jpg"], names(h))
        # ---- closing one leaves the other
        spare(h); w = next(w for w in all_(h) if title(w) == "p01.jpg"); w.key(0x1B); ok("closing one keeps the other", until(lambda: names(h) == ["p00.jpg"]), names(h)); ok("one visible, one hidden", until(lambda: len(all_(h, False)) == 2, 5), len(all_(h, False)))
        # ---- a window that dies
        launch(h, D / "p02.jpg"); until(lambda: len(names(h)) == 2); spare(h); kill(pid(next(w for w in all_(h) if title(w) == "p02.jpg"))); time.sleep(0.3); ok("a crash takes no other window with it", names(h) == ["p00.jpg"], names(h))
        kill(owner()["pid"]); time.sleep(0.3); launch(h, D / "p03.jpg"); ok("opens also when the hidden one died", until(lambda: names(h) == ["p00.jpg", "p03.jpg"], 3), names(h))
        # ---- many at once
        t = time.perf_counter(); [launch(h, D / f"p{i:02}.jpg") for i in range(4, 14)]; want = ["p00.jpg"] + [f"p{i:02}.jpg" for i in range(3, 14)]
        ok("ten more at the same moment", until(lambda: names(h) == want, 20), names(h)); print(f"ten windows after {time.perf_counter() - t:.1f} s")
        r = [rect(w)[:2] for w in all_(h)]; near = sum(1 for i, x in enumerate(r) for y in r[:i] if max(abs(x[0] - y[0]), abs(x[1] - y[1])) < 12); ok("hardly any hides another", near <= 3, near)
        done(h)
        # ---- side by side
        launch(h, D / "p00.jpg"); until(lambda: names(h) == ["p00.jpg"]); spare(h); launch(h, D / "p01.jpg"); until(lambda: "p01.jpg" in names(h)); time.sleep(0.8)
        a = next(w for w in all_(h) if title(w) == "p00.jpg"); b = next(w for w in all_(h) if title(w) == "p01.jpg"); a.key(0x43); time.sleep(1.0); ra, rb = rect(a), rect(b); sw = u.GetSystemMetrics(0)
        ok("compare puts them beside each other", abs(ra[2] - rb[0]) < 30 or abs(rb[2] - ra[0]) < 30, (ra, rb)); ok("both together fill the screen", abs((ra[2] - ra[0]) + (rb[2] - rb[0]) - sw) < 60, (ra, rb, sw))
        shutil.copy(D / "p00.jpg", D / "same.jpg"); launch(h, D / "same.jpg"); until(lambda: "same.jpg" in names(h)); c = next(w for w in all_(h) if title(w) == "same.jpg"); time.sleep(0.6); c.key(0x43); time.sleep(0.9)
        for w in (a, b, c): ok("three stand in a row", abs(rect(w)[2] - rect(w)[0] - sw / 3) < 40, rect(w))
        cw, ch = c.size()
        for _ in range(9): c.wheel(120, cw * 0.4, ch * 0.45); time.sleep(0.03)
        time.sleep(1.0); c.move(cw // 2, ch // 2); c.down(cw // 2, ch // 2); [(c.move(cw // 2 - 9 * i, ch // 2 - 6 * i, True), time.sleep(0.012)) for i in range(1, 14)]; time.sleep(0.12); c.up(cw // 2 - 117, ch // 2 - 78); time.sleep(3.2)
        ga, gc = a.grab(), c.grab(); m = (min(ga.shape[0], gc.shape[0]), min(ga.shape[1], gc.shape[1])); d = np.abs(ga[:m[0], :m[1]].astype(int) - gc[:m[0], :m[1]])[80:-120, 60:-60]
        ok("the same picture in two linked windows looks the same after zooming and dragging", (d > 24).mean() < 0.04, ((d > 24).mean(), a.size(), c.size())); Image.fromarray(np.hstack([ga[:m[0], :m[1]], gc[:m[0], :m[1]]])).save(D / "linked.png")
        c.key(0x43); time.sleep(0.3); g0 = a.grab(); c.key(0x30); time.sleep(0.8); ok("C again: they move on their own", np.abs(a.grab()[100:-150].astype(int) - g0[100:-150]).mean() < 2); done(h)
        # ---- compare with only one window brings the next photo
        launch(h, D / "p05.jpg"); until(lambda: names(h) == ["p05.jpg"]); time.sleep(0.8); all_(h)[0].key(0x43); ok("compare alone opens the next one beside it", until(lambda: names(h) == ["p05.jpg", "p06.jpg"]), names(h)); x = lambda: sorted(rect(w) for w in all_(h)); ok("side by side", until(lambda: len(x()) == 2 and abs(x()[0][2] - x()[1][0]) < 30, 5), x()); done(h)
        # ---- songs and films share one player, photos keep their own windows
        for n, f in (("s1.mp3", "sine=300:d=40"), ("s2.mp3", "sine=500:d=40"), ("s3.wav", "sine=700:d=40"), ("v1.mp4", "testsrc=d=40:s=640x360"), ("v2.mp4", "testsrc2=d=40:s=640x360")): subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i", f, str(D / n)], check=True)
        launch(h, D / "s1.mp3"); ok("a song opens", until(lambda: names(h) == ["s1.mp3"]), names(h)); one = pid(all_(h)[0]); spare(h)
        for n in ("s2.mp3", "s3.wav", "v1.mp4", "v2.mp4"): launch(h, D / n); ok(f"{n} takes the place of the one before", until(lambda: names(h) == [n]) and pid(all_(h)[0]) == one, names(h)); time.sleep(0.8); ok(f"{n}: still one window", names(h) == [n], names(h))
        launch(h, D / "p00.jpg"); ok("a photo leaves the player alone", until(lambda: names(h) == ["p00.jpg", "v2.mp4"]), names(h)); time.sleep(0.5)
        launch(h, D / "s1.mp3"); ok("a song beside a photo goes to the player", until(lambda: names(h) == ["p00.jpg", "s1.mp3"]), names(h)); time.sleep(0.6); ok("and only there", names(h) == ["p00.jpg", "s1.mp3"], names(h))
        launch(h, D / "p01.jpg"); ok("another photo has a window of its own", until(lambda: names(h) == ["p00.jpg", "p01.jpg", "s1.mp3"]), names(h)); time.sleep(0.5)
        [launch(h, D / n) for n in ("s2.mp3", "s3.wav", "v1.mp4", "v2.mp4")]; time.sleep(2.5); v = names(h); ok("four at the same moment: still one player", len(v) == 3 and v[:2] == ["p00.jpg", "p01.jpg"], v)
        w = next(w for w in all_(h) if title(w) == v[2]); w.key(0x45); time.sleep(1.2); launch(h, D / "s1.mp3"); ok("a film in the editor is left alone", until(lambda: len(names(h)) == 4 and v[2] in names(h) and "s1.mp3" in names(h)), names(h)); done(h)
        launch(h, D / "p00.jpg"); until(lambda: names(h) == ["p00.jpg"]); spare(h); launch(h, D / "s1.mp3"); ok("a first song does not replace a photo", until(lambda: names(h) == ["p00.jpg", "s1.mp3"]), names(h)); done(h)
        launch(h, D / "s1.mp3"); until(lambda: names(h) == ["s1.mp3"]); spare(h); kill(owner()["pid"]); time.sleep(0.5); launch(h, D / "s2.mp3"); ok("the hidden one died: the song still goes to the player", until(lambda: names(h) == ["s2.mp3"], 15), names(h)); ok("and there is a hidden one again", spare(h)); done(h)
        [launch(h, D / n) for n in ("s1.mp3", "s2.mp3", "v1.mp4")]; time.sleep(3); ok("three songs while nothing runs: one window", len(names(h)) == 1, names(h)); done(h)
        (DATA / "settings.json").write_text(json.dumps({"stay_ready": False})); launch(h, D / "p00.jpg"); until(lambda: names(h) == ["p00.jpg"]); time.sleep(0.5); [launch(h, D / n) for n in ("s1.mp3", "s2.mp3", "s3.wav", "v1.mp4")]; time.sleep(4); v = names(h); ok("four songs beside a photo, no hidden one: one player", len(v) == 2 and v[0] == "p00.jpg", v)
        w = next(w for w in all_(h) if title(w) == v[1]); w.key(G := 0x47); time.sleep(1.2); launch(h, D / ("s1.mp3" if v[1] != "s1.mp3" else "s2.mp3")); ok("a player with the overview open is left alone", until(lambda: len(names(h)) == 3), names(h)); done(h)
        (DATA / "settings.json").write_text(json.dumps({"stay_ready": False})); launch(h, D / "p00.jpg"); until(lambda: names(h) == ["p00.jpg"]); launch(h, D / "s1.mp3"); until(lambda: len(names(h)) == 2); time.sleep(3.2); (DATA / "settings.json").write_text(json.dumps({"stay_ready": False, "one_player": False})); launch(h, D / "s2.mp3"); ok("a setting changed in another window counts", until(lambda: len(names(h)) == 3), names(h)); done(h)
        (DATA / "settings.json").write_text(json.dumps({"one_player": False})); launch(h, D / "s1.mp3"); until(lambda: names(h) == ["s1.mp3"]); spare(h); launch(h, D / "s2.mp3"); ok("setting: every song in a window of its own", until(lambda: names(h) == ["s1.mp3", "s2.mp3"]), names(h)); done(h)
        (DATA / "settings.json").write_text(json.dumps({"one_window": True})); launch(h, D / "p00.jpg"); until(lambda: names(h) == ["p00.jpg"]); launch(h, D / "s1.mp3"); ok("setting: everything in one window, songs too", until(lambda: names(h) == ["s1.mp3"]), names(h)); done(h); (DATA / "settings.json").unlink()
        # ---- one window for people who want that
        DATA.mkdir(exist_ok=True); (DATA / "settings.json").write_text(json.dumps({"one_window": True})); launch(h, D / "p00.jpg"); until(lambda: names(h) == ["p00.jpg"]); launch(h, D / "p01.jpg"); ok("setting: the file opens in the window that is there", until(lambda: names(h) == ["p01.jpg"]) and len(all_(h, False)) == 1, names(h)); done(h); (DATA / "settings.json").unlink()
        # ---- a file opened right after everything was closed
        launch(h, D / "p00.jpg"); until(lambda: names(h) == ["p00.jpg"]); spare(h); ask("quit"); time.sleep(0.05); t = time.perf_counter(); launch(h, D / "p01.jpg"); ok("a file right after closing opens within 3 s", until(lambda: "p01.jpg" in names(h), 3), names(h)); print(f"after closing: {(time.perf_counter() - t) * 1e3:.0f} ms"); time.sleep(1); done(h)
        # ---- several files in one call, folders and archives
        launch(h, D / "p03.jpg", D / "p07.jpg", D / "sub/s1.jpg", exe=EXE); until(lambda: names(h) == ["p03.jpg"]); w = all_(h)[0]; time.sleep(0.6); w.key(0x27); ok("several files: one window goes through exactly these", until(lambda: names(h) == ["p07.jpg"]), names(h)); time.sleep(0.2); w.key(0x27); ok("also from another folder", until(lambda: names(h) == ["s1.jpg"]), names(h)); w.key(0x1B); ok("and closes", until(lambda: not all_(h, False)))
        launch(h, D / "sub"); ok("a folder opens with its first picture", until(lambda: names(h) == ["s0.jpg"]), names(h)); done(h)
        with zipfile.ZipFile(D / "book.cbz", "w", zipfile.ZIP_DEFLATED) as z: [z.write(D / f"p0{i}.jpg", f"ch{i // 2}/page {i}.jpg") for i in range(4)]; z.writestr("evil.exe", b"MZ"); z.write(D / "p04.jpg", "../../out.jpg")
        launch(h, D / "book.cbz"); ok("a comic book opens", until(lambda: names(h) == ["page 0.jpg"]), names(h)); time.sleep(0.6); w = all_(h)[0]; [(w.key(0x27), time.sleep(0.25)) for _ in range(2)]; ok("its chapters follow each other", names(h) == ["page 2.jpg"], names(h)); un = list(DATA.glob("archive-*")); ok("unpacked in our own folder", len(un) == 1 and not list(DATA.rglob("*.exe")) and not list(DATA.parent.rglob("out.jpg"))); done(h)
        launch(h, D / "p00.jpg"); until(lambda: names(h) == ["p00.jpg"]); ok("the unpacked copies are tidied up", until(lambda: not list(DATA.glob("archive-*")), 4), list(DATA.glob("archive-*"))); done(h)
        # ---- settings of two windows do not overwrite each other
        launch(h, D / "p00.jpg"); until(lambda: names(h) == ["p00.jpg"]); spare(h); launch(h, D / "p01.jpg"); until(lambda: "p01.jpg" in names(h)); time.sleep(0.8); a, b = [next(w for w in all_(h) if title(w) == n) for n in ("p00.jpg", "p01.jpg")]
        a.key(0x49); time.sleep(0.9); b.key(0x54); time.sleep(0.9); s = json.loads((DATA / "settings.json").read_text()); ok("both changes are on disk", s["info"] and s["strip"], {x: s[x] for x in ("info", "strip")}); done(h)
    print(f"{sum(results)} of {len(results)} passed"); return sum(results) != len(results)


SID = sid()
def stop(): subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", str(ROOT / "tools/stop_tests.ps1")], capture_output=True)
if __name__ == "__main__":
    stop()
    # Windows start windows here, and those outlive a test that fails.
    try: r = main()
    finally: stop()
    sys.exit(r)
