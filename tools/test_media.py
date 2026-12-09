"""Videos and sound as a person uses them, silent and on an invisible desktop. Prints only failures, numbers and a total."""
import sys, time, json, shutil
sys.path.insert(0, str(__import__("pathlib").Path(__file__).parent))
from harness import *
from test_viewer import ok, results, ctl, press
import numpy as np
from PIL import Image
T, O = ROOT / "testdata", ROOT / "out"; V, S = T / "video", T / "audio"; DATA = O / "data-media"; shutil.rmtree(DATA, ignore_errors=True); V.mkdir(exist_ok=True)
FPS, BITS = 30, 12
def ff(*a): subprocess.run(["ffmpeg", "-v", "error", "-y", *map(str, a)], check=True)
def make():
    """Every frame carries its own number as 12 black or white blocks."""
    if subprocess.run(["ffprobe", "-v", "quiet", str(V / "b frames.mp4")]).returncode:  # missing or unfinished
        p = subprocess.Popen(["ffmpeg", "-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "gray", "-s", "1280x720", "-r", str(FPS), "-i", "-", "-f", "lavfi", "-i", "sine=f=440:d=40", "-c:v", "libx264", "-preset", "veryfast", "-g", "250", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest", str(V / "b frames.mp4")], stdin=subprocess.PIPE); x = np.arange(1280)
        for n in range(40 * FPS):
            f = np.tile((110 + 60 * np.sin(x / 90 + n / 20)).astype(np.uint8), (720, 1)); f[300:401, 40:1240] = np.repeat([235 if n >> i & 1 else 16 for i in range(BITS)], 100).astype(np.uint8); p.stdin.write(f.tobytes())
        p.stdin.close(); p.wait()
    if not (V / "c tracks.mkv").exists(): (V / "s.srt").write_text("1\n00:00:00,500 --> 00:00:08,000\nHello subtitles\n"); ff("-i", V / "b frames.mp4", "-f", "lavfi", "-i", "sine=f=880:d=10", "-i", V / "s.srt", "-t", 10, "-map", "0:v", "-map", "0:a", "-map", "1:a", "-map", "2", "-c:v", "copy", "-c:a", "aac", "-c:s", "srt", "-metadata:s:a:0", "language=eng", "-metadata:s:a:1", "language=nld", "-metadata:s:s:0", "language=eng", V / "c tracks.mkv"); (V / "s.srt").unlink()
    if not (V / "d long.mp4").exists(): ff("-f", "lavfi", "-i", "testsrc2=s=640x360:r=25:d=400", "-c:v", "libx264", "-preset", "ultrafast", "-g", "50", "-pix_fmt", "yuv420p", V / "d long.mp4")
    if not (V / "a photo.jpg").exists(): Image.open(S / "cover.jpg").save(V / "a photo.jpg")
    (V / "e list.mp4").write_text("#EXTM3U\nhttp://127.0.0.1:9/x.mp4\n"); (V / "f broken.mp4").write_bytes(b"\0\0\0\x18ftypmp42" + bytes(range(256)) * 40)
def number(im): y, w = im.shape[0] * 350 // 720, im.shape[1]; return sum((im[y, int((i * 100 + 90) * w / 1280)].mean() > 128) << i for i in range(BITS))
def med(a): return json.loads(a.ask("media"))
def wait(a, c, t=10):
    e = time.time() + t
    while time.time() < e:
        m = med(a)
        if m and c(m): return m
        time.sleep(0.01)
    raise TimeoutError(json.dumps(m)[:600])
def playing(a, f): return wait(a, lambda m: m["ready"] and m["file"] and m["file"].endswith(f) and a.stats()["shown"] == f)
def frame(a):
    f = DATA / "clip.png"; f.unlink(missing_ok=True); a.ask("mods ctrl"); a.key(0x43); a.stats(); a.ask("mods none"); e = time.time() + 5
    while not f.exists() and time.time() < e: time.sleep(0.02)
    time.sleep(0.05); return np.asarray(Image.open(f).convert("RGB"))
def real(a): return Window.grab(a)
def main():
    make()
    with Hidden() as h:
        a = h.app(inst="-media"); a.ask("mods none"); a.ask("set loop_short false"); a.resize(1300, 820)
        # ---- a video opens, moves and is really in the window
        a.open(V / "b frames.mp4"); m = playing(a, "b frames.mp4"); s = a.stats(); print("first video, app ready, player cold:", s["marks"]); time.sleep(0.8); m2 = med(a); ok("plays", m2["pos"] > 0.4 and not m2["paused"], m2["pos"]); ok("size", m2["size"] == [1280, 720]); time.sleep(0.2); im = real(a); ok("the film is in the window", im[60:700].std() > 20, im.std()); a.save(O / "video.png"); Image.fromarray(im).save(O / "video_real.png"); print("decoder:", m2["hwdec"], "dropped:", m2["dropped"])
        # ---- keys
        a.key(0x20); m = wait(a, lambda m: m["paused"]); time.sleep(0.2); n0 = number(frame(a)); p0 = med(a)["pos"]; ok("pause keeps the frame", number(frame(a)) == n0 and abs(n0 / FPS - p0) < 0.06, (n0, p0))
        a.key(0xBE); time.sleep(0.3); n1 = number(frame(a)); ok("one frame on", n1 == n0 + 1, (n0, n1)); a.key(0xBC); time.sleep(0.5); ok("one frame back", number(frame(a)) == n0, number(frame(a)))
        a.key(0x27); wait(a, lambda m: not m["seeking"]); time.sleep(0.25); n2 = number(frame(a)); ok("five seconds on, exact", abs(n2 - n0 - 150) <= 1, (n0, n2)); a.key(0x25); wait(a, lambda m: not m["seeking"]); time.sleep(0.25); ok("and back", abs(number(frame(a)) - n0) <= 1)
        v = med(a)["volume"]; a.wheel(-120, 600, 300); time.sleep(0.1); ok("wheel is volume", med(a)["volume"] == v - 5); a.key(0x4D); time.sleep(0.1); ok("mute", med(a)["muted"]); a.key(0x4D)
        # ---- click, double click, hold
        a.click(600, 300); wait(a, lambda m: not m["paused"]); a.click(600, 300); ok("click pauses at once", wait(a, lambda m: m["paused"], 1)); time.sleep(0.6); a.key(0x20); wait(a, lambda m: not m["paused"]); w0 = a.size(); a.dbl(600, 300); time.sleep(0.5); ok("double click is full screen and goes on playing", a.size() != w0 and not med(a)["paused"], (w0, a.size())); a.key(0x1B); time.sleep(0.3); ok("escape leaves full screen", a.size() == w0)
        a.move(600, 300); a.down(600, 300); time.sleep(0.6); ok("held is 2x", med(a)["speed"] == 2); a.up(600, 300); time.sleep(0.1); m = med(a); ok("let go is 1x and still playing", m["speed"] == 1 and not m["paused"], m["speed"])
        # ---- timeline: picture while hovering, seek, drag
        a.move(600, 500); time.sleep(0.2); c = ctl(a, "Position"); a.move(c[1] + c[3] * .5, c[2] + 12); wait(a, lambda m: m["pics"] > 0); time.sleep(0.2); a.save(O / "video_hover.png"); ms = []
        for k in (.5, .2, .9, .35, .7): a.click(c[1] + c[3] * k, c[2] + 12); wait(a, lambda m: not m["seeking"]); ms.append(round(med(a)["seek_ms"])); a.key(0x20); wait(a, lambda m: m["paused"]); time.sleep(0.2); m = med(a); ok(f"seek to {k}", abs(number(frame(a)) / FPS - m["real"]) < 0.05 and 0 <= m["pos"] / m["dur"] - k < 0.03, (number(frame(a)), m["real"], k)); a.key(0x20); wait(a, lambda m: not m["paused"])
        print("exact seek, ms:", ms); ok("exact seek within 300 ms", np.median(ms) < 300, ms)
        a.down(c[1] + 10, c[2] + 12); [(a.move(c[1] + 10 + i * 12, c[2] + 12, True), time.sleep(0.016)) for i in range(40)]; a.up(c[1] + 10 + 480, c[2] + 12); wait(a, lambda m: not m["seeking"]); time.sleep(0.1); m = med(a); ok("dragging ends where the pointer is", abs(m["pos"] / m["dur"] - 490 / c[3]) < 0.03, (m["pos"] / m["dur"], 490 / c[3]))
        # ---- speed, zoom, rotate, position
        press(a, "Speed"); a.save(O / "video_speed.png"); c = ctl(a, "1.5x"); a.click(c[1] + 20, c[2] + 10); time.sleep(0.15); ok("speed", med(a)["speed"] == 1.5)
        a.key(0x20); wait(a, lambda m: m["paused"]); [a.wheel(120, 650, 400, 8) for _ in range(6)]; time.sleep(0.6); s = a.stats(); f0 = real(a); ok("Ctrl+wheel zooms the film", s["zoom"] > 2, s["zoom"]); a.move(650, 400); a.down(650, 400); [a.move(650 - i * 10, 400, True) for i in range(1, 11)]; time.sleep(0.1); a.up(550, 400); time.sleep(0.5); ok("drag moves it", np.abs(real(a).astype(int) - f0).mean() > 2 and med(a)["paused"]); a.key(0x30); time.sleep(0.5)
        a.key(0x52); time.sleep(0.5); s = a.stats(); ok("rotate", s["zoom"] < 0.7, s["zoom"]); Image.fromarray(real(a)).save(O / "video_turned.png"); [a.key(0x52) for _ in range(3)]; time.sleep(0.3)
        a.rclick(600, 300); time.sleep(0.2); c = ctl(a, "Copy position"); a.click(c[1] + 9, c[2] + 9); time.sleep(0.2); t = (DATA / "clip.txt").read_text("utf8"); ok("copy position", t.startswith(f'"{V / "b frames.mp4"}" at 0:') and "x=" in t and "1280 x 720" in t, t)
        # ---- one sequence with photos, tracks
        a.key(0x21); a.wait(lambda s: s["shown"] == "a photo.jpg"); time.sleep(0.2); ok("sound is gone behind a photo", med(a)["file"] is None and not med(a)["attached"]); im = real(a); ok("the photo covers the film", np.abs(im[300:500, 500:800].astype(int) - 128).mean() > 5); a.key(0x22); t0 = time.perf_counter(); m = playing(a, "b frames.mp4"); print(f"back to a video: {(time.perf_counter() - t0) * 1e3:.0f} ms")
        a.key(0x22); playing(a, "c tracks.mkv"); m = wait(a, lambda m: len(m["tracks"]) == 3); ok("tracks", [t[2] for t in m["tracks"]] == ["English", "Dutch", "English"], m["tracks"]); press(a, "Subtitles and languages"); a.save(O / "video_tracks.png"); c = ctl(a, "No subtitles"); a.click(c[1] + 9, c[2] + 9); time.sleep(0.1); ok("subtitles off", not [t for t in med(a)["tracks"] if t[1] and t[3]]); press(a, "Subtitles and languages"); c = ctl(a, "Dutch"); a.click(c[1] + 9, c[2] + 9); time.sleep(0.1); ok("other language", [t[3] for t in med(a)["tracks"] if not t[1]] == [False, True])
        # ---- the end, resume
        m = med(a); c = ctl(a, "Position"); a.click(c[1] + c[3] * .985, c[2] + 12); wait(a, lambda m: m["eof"], 5); time.sleep(0.3); ok("stays on the last frame", a.stats()["shown"] == "c tracks.mkv"); a.key(0x20); m = wait(a, lambda m: not m["eof"] and not m["paused"] and m["pos"] < 2, 3); ok("play at the end starts over", m["pos"] < 2)
        a.open(V / "d long.mp4"); playing(a, "d long.mp4"); time.sleep(0.3); c = ctl(a, "Position"); a.click(c[1] + c[3] / 2, c[2] + 12); wait(a, lambda m: not m["seeking"] and m["pos"] > 190); time.sleep(0.2); a.key(0x21); playing(a, "c tracks.mkv"); time.sleep(0.2); a.key(0x22); m = playing(a, "d long.mp4"); ok("long videos continue", 195 < m["pos"] < 210 and "Continues at 3:2" in a.stats()["toast"], (m["pos"], a.stats()["toast"])); press(a, "Start over"); m = wait(a, lambda m: not m["seeking"]); ok("start over", med(a)["pos"] < 3, med(a)["pos"])
        # ---- hostile and broken files
        a.key(0x22); s = a.wait(lambda s: s["err"], 8); ok("a list of links is not a film", "not what" in s["err"] or "Unsupported" in s["err"], s["err"]); a.key(0x22); s = a.wait(lambda s: s["shown"] == "f broken.mp4" and s["err"], 8); ok("broken film says so", "Damaged" in s["err"], s["err"]); a.save(O / "video_broken.png")
        # ---- sound
        a.open(S / "01 song.mp3"); t0 = time.perf_counter(); m = playing(a, "01 song.mp3"); s = a.stats(); print("first sound:", s["marks"]); m = wait(a, lambda m: m["wave_done"], 20); print(f"waveform of 5 minutes after {(time.perf_counter() - t0) * 1e3:.0f} ms"); ok("all of the sound", abs(m["wave"] / 44100 - 300) < 0.2, m["wave"]); ok("only songs in the list", s["count"] == 8 or a.wait(lambda s: s["count"] == 8, 3), s["count"]); ok("names", m["title"] == "Five Minutes" and m["by"] == "Test Tones, Measured", (m["title"], m["by"])); wait(a, lambda m: m["cover"]); time.sleep(0.3); a.save(O / "sound.png")
        c = ctl(a, "Position"); X = 48 + (a.size()[0] - 96) * .5; a.click(X, c[2] + c[4] / 2); m = wait(a, lambda m: not m["seeking"]); ok("click in the sound", abs(med(a)["pos"] - 150) < 1, med(a)["pos"]); [a.wheel(120, X, c[2] + 50, 8) for _ in range(55)]; time.sleep(1.5); m = wait(a, lambda m: m["detail"]); a.move(X + 60, c[2] + 40); time.sleep(0.2); a.save(O / "sound_close.png"); ok("down to single samples", m["wzoom"] > 4, m["wzoom"]); [a.wheel(-120, X, c[2] + 50, 8) for _ in range(60)]; time.sleep(0.8)
        a.rclick(X, c[2] + c[4] / 2); time.sleep(0.2); q = ctl(a, "Copy position"); a.click(q[1] + 9, q[2] + 9); time.sleep(0.2); t = (DATA / "clip.txt").read_text("utf8"); ok("copy a moment", "01 song.mp3\" at 2:" in t and t.endswith("(of 5:00.000)") or "(of 5:00.0" in t, t)
        n = 0
        for f in ("02 short.flac", "03 plain.wav", "04 apple.m4a", "05 o.opus", "06 v.ogg", "07 win.wma", "08 mac.aiff"): a.key(0x22); m = playing(a, f); m = wait(a, lambda m: m["wave_done"]); time.sleep(0.2); m = med(a); ok("plays " + f, m["audio"] and m["pos"] > 0 and m["wave"] > 8 * 44100 * .97 and not m["paused"], m)
        a.open(S / "07 win.wma"); playing(a, "07 win.wma"); time.sleep(0.2); X = 48 + (a.size()[0] - 96) * .97; a.move(700, 300); time.sleep(0.2); c = ctl(a, "Position"); a.click(X, c[2] + 40); m = playing(a, "08 mac.aiff"); ok("the next song starts by itself", not m["paused"]); u.ShowWindow(W.HWND(a.h), 6); time.sleep(0.6); p = med(a)["pos"]; time.sleep(0.5); ok("goes on while minimised", med(a)["pos"] > p + 0.3); u.ShowWindow(W.HWND(a.h), 4)
        # ---- other sizes
        a.resize(520, 420); time.sleep(0.4); a.save(O / "sound_small.png"); a.resize(1300, 820); a.ask("set theme light"); time.sleep(0.4); a.save(O / "sound_light.png"); a.ask("set theme dark")
        # ---- closing stops everything, warm start
        a.post(0x10); time.sleep(0.4); s = a.stats(); ok("closing stops the sound", not s["visible"] and med(a)["file"] is None); time.sleep(0.5); s = a.stats(); print("hidden with a warm player: private", s["private_mb"], "working", s["working_mb"], "MB"); ok("hidden memory", s["working_mb"] < 60, s["working_mb"]); L = []
        for k in range(8): a.open(V / "b frames.mp4"); playing(a, "b frames.mp4"); L.append(a.stats()["marks"]["first drawn"]); a.post(0x10); time.sleep(0.5)
        print("video, app ready, player warm, ms to the first frame:", [round(x) for x in L]); ok("first frame within 150 ms", np.percentile(L, 95) < 150, L); a.close()
        a = h.app(inst="-media"); time.sleep(4.5); s = a.stats(); print("fresh hidden app after warming:", s["private_mb"], s["working_mb"], "MB"); a.open(V / "b frames.mp4"); playing(a, "b frames.mp4"); x = a.stats()["marks"]["first drawn"]; print(f"first video after a fresh start: {x:.0f} ms"); ok("first video of the day within 150 ms", x < 150, x); a.close(); L = []
        for k in range(3): b = h.app(V / "b frames.mp4", inst="-media"); playing(b, "b frames.mp4"); L.append(b.stats()["marks"]["first drawn"]); b.close()
        print("video, app closed:", [round(x) for x in L]); ok("app closed within 450 ms", np.median(L) < 450, L)
    shutil.rmtree(DATA, ignore_errors=True); print(f"{sum(results)} of {len(results)} passed"); sys.exit(sum(results) != len(results))
if __name__ == "__main__": main()
