"""Clearpane against Windows Photos, checked against the real picture.  python tools/race_fair.py <files comma> <rounds> [limit seconds]
Each round: start the app with the file, photograph its window every few ms, and find the picture in each frame by template matching.
'recognisable' = the time from which every frame contains the picture (match >= MATCH). A round where the picture never shows counts as failed.
Clearpane runs on an invisible desktop. Photos is a Store app: it is opened the way Windows opens a file in it (the ms-photos: link),
which shows its window on the real screen for a few seconds per round. Every Photos.exe is closed before its round, so each start is cold.
Writes out/fair_<date>.txt (one line per round) and the last frame of every round to out/fair/."""
import sys, os, time, subprocess, datetime
sys.path.insert(0, str(__import__("pathlib").Path(__file__).parent))
from harness import *
import numpy as np, cv2, psutil
from PIL import Image
Image.MAX_IMAGE_PIXELS = None

T = ROOT / "testdata"; O = ROOT / "out" / "fair"; O.mkdir(parents=True, exist_ok=True)
MATCH = 0.8
TW = 64  # the picture is searched for at 64 pixels wide


def truth(f):
    im = Image.open(f); im.draft("L", (256, 256)); im = im.convert("L"); im.thumbnail((TW, TW * 4))
    return np.asarray(im, np.float32)


def found(frame, t):
    """Best normalised correlation of the picture anywhere in the frame, at any size from 30% to 100% of the window width."""
    g = cv2.cvtColor(frame, cv2.COLOR_RGB2GRAY).astype(np.float32)
    best = -1.0
    for share in np.arange(0.30, 1.01, 0.05):
        k = TW / (g.shape[1] * share)
        s = cv2.resize(g, (max(TW + 1, int(g.shape[1] * k)), max(t.shape[0] + 1, int(g.shape[0] * k))), interpolation=cv2.INTER_AREA)
        if s.shape[0] < t.shape[0] or s.shape[1] < t.shape[1]: continue
        best = max(best, float(cv2.matchTemplate(s, t, cv2.TM_CCOEFF_NORMED).max()))
    return best


NAMES = {}
u.OpenDesktopW.restype = W.HANDLE
DEFAULT = u.OpenDesktopW("Default", 0, False, 0x0001 | 0x0040)  # read and list windows on the real desktop


def photos_pids():
    """Process names are cached per pid, so this costs about a millisecond instead of a full process scan."""
    out = set()
    for pid in psutil.pids():
        if pid not in NAMES:
            try: NAMES[pid] = psutil.Process(pid).name().lower()
            except Exception: NAMES[pid] = ""
        if NAMES[pid] == "photos.exe": out.add(pid)
    return out


def photos_windows(h):
    """Photos opens on the real desktop (Store apps ignore the invisible one); look on both."""
    pids, out = photos_pids(), []
    def cb(w, _):
        p = W.DWORD(); u.GetWindowThreadProcessId(w, C.byref(p))
        if p.value in pids and u.IsWindowVisible(w): out.append(Window(w))
        return True
    for d in (DEFAULT, h.d): u.EnumDesktopWindows(d, ENUM(cb), 0)
    return out


def kill_photos():
    subprocess.run(["taskkill", "/F", "/IM", "Photos.exe"], capture_output=True); time.sleep(1.5); NAMES.clear()


def race(h, app, f, limit, tag):
    t = truth(f); shots = []
    if app == "photos":
        kill_photos(); t0 = time.perf_counter(); os.startfile("ms-photos:viewer?fileName=" + str(f)); p = None
        wins = lambda: photos_windows(h)
    else:
        env = {"CLEARPANE_INSTANCE": "-race", "CLEARPANE_TEST": "1"}
        t0 = time.perf_counter(); p = h.run(EXE, f, env=env)
        wins = lambda: h.windows(p.pid)
    last = None
    while time.perf_counter() - t0 < limit:
        ws = [w for w in wins() if w.size()[0] > 300]
        if ws:
            w = max(ws, key=lambda w: w.size()[0] * w.size()[1]); a = w.grab()
            if a is not None: shots.append((time.perf_counter() - t0, a)); last = a
        time.sleep(0.004)
    if p is not None: k.TerminateProcess(p.hp, 1)
    else: kill_photos()
    if last is None: return {"picture": False, "why": "no window"}
    Image.fromarray(last).save(O / f"{tag}.png")
    scores = [(ts, found(a, t)) for ts, a in shots]
    rec = None
    for ts, sc in scores:
        if sc >= MATCH: rec = ts if rec is None else rec
        else: rec = None
    return {"window": round(shots[0][0], 3), "recognisable": None if rec is None else round(rec, 3), "picture": rec is not None,
            "final_match": round(scores[-1][1], 3), "shots": len(shots)}


def main():
    files = sys.argv[1].split(","); rounds = int(sys.argv[2]); limit = float(sys.argv[3]) if len(sys.argv) > 3 else 10
    log = ROOT / "out" / f"fair_{datetime.date.today()}.txt"
    with Hidden("Fair") as h, open(log, "a", encoding="utf8") as out:
        for f in files:
            for i in range(rounds):
                for app in ("clearpane", "photos"):  # take turns, so background load hits both alike
                    r = race(h, app, T / f, limit, f"{app}_{Path(f).stem}_{i}")
                    line = f"{f} {app} {r}"; print(line, flush=True); out.write(line + "\n"); out.flush()


if __name__ == "__main__":
    main()
