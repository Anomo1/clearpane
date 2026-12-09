"""Screenshots and the zoom animation for the README, made with the real app on an invisible desktop.  python tools/readme_shots.py [names]
Writes docs/*.png and docs/zoom.gif. Needs testdata/ (orion.jpeg, carina25.jpg, photo12.jpg, audio/) and ffmpeg.
Pictures are opened from C:/Users/Public/Pictures/Clearpane (hard links), so no private folder shows in a screenshot."""
import sys, os, time, json, shutil, subprocess
sys.path.insert(0, str(__import__("pathlib").Path(__file__).parent))
from harness import *
from test_viewer import ctl
from PIL import Image

T, D = ROOT / "testdata", ROOT / "docs"
P = Path("C:/Users/Public/Pictures/Clearpane")
FF = "C:/ffmpeg/bin/ffmpeg.exe"
W, H = 1400, 880
ONLY = set(sys.argv[1:])


def want(n): return not ONLY or n in ONLY


def settle(a, name, t=120):
    a.wait(lambda s: s["shown"] == name and s["rough"] == 0, t)
    time.sleep(0.6)


def quiet(a):
    """Controls fade out 2 s after the last movement."""
    time.sleep(2.6); a.stats()


def shot(a, name, img=None):
    Image.fromarray(a.grab() if img is None else img).save(D / name, optimize=True); print("wrote", name)


def press(a, label):
    c = ctl(a, label)
    if c: a.click(c[1] + c[3] / 2, c[2] + c[4] / 2); time.sleep(0.5)
    return c


def stage():
    """Neutral copies: hard links cost no space. The film is a slow pan over a Roman picture with the test tone."""
    P.mkdir(parents=True, exist_ok=True)
    for n in ("orion.jpeg", "carina25.jpg", "photo12.jpg"):
        if not (P / n).exists(): os.link(T / n, P / n)
    if not (P / "01 song.mp3").exists(): os.link(T / "audio" / "01 song.mp3", P / "01 song.mp3")
    film = P / "Carina pan.mp4"
    if not film.exists():
        subprocess.run([FF, "-v", "error", "-y", "-loop", "1", "-i", str(T / "photo12.jpg"), "-i", str(T / "audio" / "01 song.mp3"),
                        "-filter_complex", "[0]scale=3200:-1,zoompan=z='1.0+0.0025*on':x='iw/2-(iw/zoom/2)+on*2':y='ih/2-(ih/zoom/2)':d=360:s=1280x720:fps=30,format=yuv420p[v]",
                        "-map", "[v]", "-map", "1:a", "-t", "12", "-c:v", "libx264", "-crf", "20", "-c:a", "aac", "-shortest", str(film)], check=True)
    return film


def main():
    film = stage()
    with Hidden() as h:
        a = h.app(inst="-shots", env={"CLEARPANE_DATA": str(ROOT / "out" / "data-shots")})
        a.ask("set theme \"dark\"")
        a.resize(W, H)
        cw, ch = a.size()

        if want("zoom") or want("info"):
            a.open(P / "orion.jpeg"); settle(a, "orion.jpeg", 300)
            a.wait(lambda s: s["kept"] >= s["kept_total"], 300)
            quiet(a)
        if want("zoom"):
            # From the whole 3.2 gigapixel picture to single stars in the heart of the nebula, and back.
            frames, at, gw = [], (int(cw * 0.5), int(ch * 0.47)), 560
            gh = ch * gw // cw
            def take(): frames.append(Image.fromarray(a.grab()).resize((gw, gh), Image.LANCZOS))
            for _ in range(6): take(); time.sleep(0.06)
            for i in range(34):
                if i % 2 == 0: a.wheel(120, *at)
                time.sleep(0.07); take()
            a.wait(lambda s: s["rough"] == 0, 10); time.sleep(0.3)
            for _ in range(14): take(); time.sleep(0.06)
            for i in range(16):
                if i % 2 == 0: a.wheel(-480, *at)
                time.sleep(0.07); take()
            for _ in range(6): take(); time.sleep(0.06)
            pal = [f.convert("P", palette=Image.ADAPTIVE, colors=128) for f in frames]
            pal[0].save(D / "zoom.gif", save_all=True, append_images=pal[1:], duration=70, loop=0, optimize=True)
            print("wrote zoom.gif", round((D / "zoom.gif").stat().st_size / 1e6, 2), "MB,", len(frames), "frames")
        if want("info"):
            a.key(0x30); time.sleep(0.8)
            a.key(0x49); time.sleep(0.8); quiet(a); shot(a, "info-gigapixel.png"); a.key(0x49); time.sleep(0.3)

        if want("viewer"):
            a.open(P / "carina25.jpg"); settle(a, "carina25.jpg")
            a.move(cw // 2, ch // 2); time.sleep(0.4); shot(a, "viewer.png")
            a.rclick(int(cw * 0.42), int(ch * 0.4)); time.sleep(0.8); shot(a, "right-click.png")
            a.click(10, ch - 10); time.sleep(0.3)

        if want("photo"):
            a.open(P / "photo12.jpg"); settle(a, "photo12.jpg")
            a.key(0x45); time.sleep(2.0)
            press(a, "Light"); time.sleep(0.8); a.move(cw // 3, ch // 2); time.sleep(0.5); shot(a, "photo-editor.png")
            press(a, "Cancel")

        if want("film"):
            a.open(film); a.wait(lambda s: s["cur"] == film.name or s["shown"] == film.name, 30); time.sleep(5.0)
            a.key(0x45); time.sleep(3.0); a.move(cw // 2, ch // 3); time.sleep(1.0)
            shot(a, "film-editor.png", Window.grab(a))  # the film lies in a layer below ours: photograph the whole window
            press(a, "Cancel")

        if want("sound"):
            a.open(P / "01 song.mp3"); time.sleep(6.0); a.move(cw // 2, ch // 2); time.sleep(0.5); shot(a, "sound.png")
        a.close()


if __name__ == "__main__":
    main()
