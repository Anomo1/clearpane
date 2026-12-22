"""Screenshots and animations for the README, made with the real app on an invisible desktop.  python tools/readme_shots.py [names]
names: hero viewer menu photo film sound info zoom overview (default all). Writes docs/*.jpg, docs/*.png and docs/*.webp.
Everyday pictures, the clip and the song are free files listed in docs/CREDITS.md, kept in out/everyday/.
Files are opened from C:/Users/Public/Pictures/Clearpane (copies), so no private folder shows in a screenshot."""
import sys, os, time, json, shutil, subprocess
sys.path.insert(0, str(__import__("pathlib").Path(__file__).parent))
from harness import *
from test_viewer import ctl
from PIL import Image

T, D, E = ROOT / "testdata", ROOT / "docs", ROOT / "out" / "everyday"
P = Path("C:/Users/Public/Pictures/Clearpane")
FF = "C:/ffmpeg/bin/ffmpeg.exe"
W, H = 1400, 880
ONLY = set(sys.argv[1:])
# The order the hero flips through: everyday photos, one after the other with the arrow key.
FLIP = ["stroking-a-yawning-dog.jpg", "turquoise-mountain-lake.jpg", "morning-coffee.jpg", "furry-alley-cat.jpg",
        "people-enjoying-newport-beach.jpg", "mountains-reflect-in-lake.jpg", "walking-with-my-dog.jpg", "bike-on-cobbled-street.jpg"]


def f(n):
    """Numbered names, so the folder sorts in the order the hero flips through."""
    return f"{FLIP.index(n) + 1:02d} {n}"


def want(n): return not ONLY or n in ONLY


def settle(a, name, t=120):
    a.wait(lambda s: s["shown"] == name and s["rough"] == 0, t)
    time.sleep(0.6)


def quiet(a):
    """Controls fade out 2 s after the last movement."""
    time.sleep(2.6); a.stats()


def save(img, name):
    im = Image.fromarray(img)
    if name.endswith(".jpg"): im.save(D / name, quality=90, optimize=True, progressive=True)
    else: im.save(D / name, optimize=True)
    print("wrote", name)


def press(a, label):
    c = ctl(a, label)
    if c: a.click(c[1] + c[3] / 2, c[2] + c[4] / 2); time.sleep(0.5)
    return c


def gif(frames, name, ms=70):
    """Animated WebP: a third of a GIF's size for photographs, and GitHub shows it like any picture."""
    frames[0].save(D / name, save_all=True, append_images=frames[1:], duration=ms, loop=0, quality=72, method=6)
    print("wrote", name, round((D / name).stat().st_size / 1e6, 2), "MB,", len(frames), "frames")


def stage():
    """Neutral folder with everyday files. The clip becomes an ordinary MP4, the song gets a cover."""
    P.mkdir(parents=True, exist_ok=True)
    for n in FLIP:
        if not (P / f(n)).exists(): shutil.copy2(E / n, P / f(n))
    big = P / "Big"; big.mkdir(exist_ok=True)
    if not (big / "orion.jpeg").exists(): os.link(T / "orion.jpeg", big / "orion.jpeg")
    clip = P / "Body surfing.mp4"
    if not clip.exists():
        subprocess.run([FF, "-v", "error", "-y", "-i", str(E / "Body_surfing_a_wave.webm"), "-vf", "scale=1920:-2", "-c:v", "libx264", "-crf", "20",
                        "-c:a", "aac", str(clip)], check=True)
    song = P / "Carefree.mp3"
    if not song.exists():
        subprocess.run([FF, "-v", "error", "-y", "-i", str(E / "Carefree.mp3"), "-i", str(E / "morning-coffee.jpg"), "-map", "0:a", "-map", "1",
                        "-c:a", "copy", "-c:v", "mjpeg", "-vf", "scale=800:-2", "-disposition:v", "attached_pic", "-id3v2_version", "3", str(song)], check=True)
    return clip, song


def main():
    clip, song = stage()
    with Hidden() as h:
        a = h.app(inst="-shots", env={"CLEARPANE_DATA": str(ROOT / "out" / "data-shots")})
        a.ask("set theme \"dark\"")
        a.resize(W, H)
        cw, ch = a.size()
        gw = 600; gh = ch * gw // cw
        small = lambda: Image.fromarray(a.grab()).resize((gw, gh), Image.LANCZOS)

        if want("hero"):
            # Arrow key through a folder of ordinary photos, then zoom into the last one down to the cobblestones.
            a.open(P / f(FLIP[0])); settle(a, f(FLIP[0])); quiet(a)
            frames = []
            for i, n in enumerate(FLIP):
                if i: a.key(0x27); a.wait(lambda s: s["shown"] == f(n), 5, 0.01)
                t = time.time()
                while time.time() - t < 0.75: frames.append(small()); time.sleep(0.05)
            at = (int(cw * 0.36), int(ch * 0.62))
            for i in range(24):
                if i % 2 == 0: a.wheel(120, *at)
                time.sleep(0.06); frames.append(small())
            for _ in range(12): frames.append(small()); time.sleep(0.05)
            gif(frames, "hero.webp")

        if want("viewer"):
            n = f("turquoise-mountain-lake.jpg"); a.open(P / n); settle(a, n)
            a.move(cw // 2, ch // 2); time.sleep(0.4); save(a.grab(), "viewer.jpg")

        if want("overview"):
            n = f("turquoise-mountain-lake.jpg"); a.open(P / n); settle(a, n); a.key(0x47); a.wait(lambda s: json.loads(a.ask("grid"))["waiting"] == 0, 30)
            a.ask("set grid 300")
            a.wait(lambda s: json.loads(a.ask("grid"))["waiting"] == 0, 30); a.key(0x24); a.ask("mods none"); a.key(0x20); a.key(0x27); a.key(0x20); a.key(0x27); a.key(0x27); a.key(0x20)
            a.move(900, 700); time.sleep(0.8); save(a.grab(), "overview.jpg"); a.key(0x1B); a.key(0x1B); time.sleep(0.3)

        if want("menu"):
            n = f("furry-alley-cat.jpg"); a.open(P / n); settle(a, n)
            a.rclick(int(cw * 0.5), int(ch * 0.42)); time.sleep(0.8); save(a.grab(), "right-click.jpg")
            a.click(10, ch - 10); time.sleep(0.3)

        if want("photo"):
            n = f("people-enjoying-newport-beach.jpg")
            a.open(P / n); settle(a, n)
            a.key(0x45); time.sleep(2.0)
            press(a, "Light"); time.sleep(0.8); a.move(cw // 3, ch // 2); time.sleep(0.5); save(a.grab(), "photo-editor.jpg")
            press(a, "Cancel")

        if want("info"):
            n = f("stroking-a-yawning-dog.jpg")
            a.open(P / n); settle(a, n); a.key(0x49); time.sleep(0.8); quiet(a); save(a.grab(), "info.jpg"); a.key(0x49); time.sleep(0.3)

        if want("film"):
            a.open(clip); a.wait(lambda s: s["cur"] == clip.name or s["shown"] == clip.name, 30); time.sleep(4.0)
            a.key(0x45); time.sleep(3.0); a.move(cw // 2, ch // 3); time.sleep(1.0)
            save(Window.grab(a), "film-editor.jpg")  # the film lies in a layer below ours: photograph the whole window
            press(a, "Cancel")

        if want("sound"):
            a.open(song); time.sleep(8.0); a.move(cw // 2, ch // 2); time.sleep(0.5); save(a.grab(), "sound.png")

        if want("zoom"):
            # A 3.2 gigapixel picture, from the whole to single stars, and back.
            a.open(P / "Big" / "orion.jpeg"); settle(a, "orion.jpeg", 300)
            a.wait(lambda s: s["kept"] >= s["kept_total"], 300); quiet(a)
            frames, at = [], (int(cw * 0.5), int(ch * 0.47))
            for _ in range(6): frames.append(small()); time.sleep(0.06)
            for i in range(34):
                if i % 2 == 0: a.wheel(120, *at)
                time.sleep(0.07); frames.append(small())
            a.wait(lambda s: s["rough"] == 0, 10); time.sleep(0.3)
            for _ in range(14): frames.append(small()); time.sleep(0.06)
            for i in range(16):
                if i % 2 == 0: a.wheel(-480, *at)
                time.sleep(0.07); frames.append(small())
            gif(frames, "gigapixel.webp")
        a.close()


if __name__ == "__main__":
    main()
