"""Damaged files in the real app: it may say "cannot be shown", but it never ends, hangs or takes all the memory.
   python tools/test_broken.py [how many] [first number] [workers]    Every number always gives the same damage. What went wrong is kept in out/broken."""
import sys, time, threading, shutil, struct, subprocess, random
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path
sys.path.insert(0, str(Path(__file__).parent))
from harness import *
T = ROOT / "testdata"; W_ = Path(r"D:/ClearpaneTest/broken"); KEEP = ROOT / "out" / "broken"; MAX = 420_000
VIDEO = {"mp4": ["-c:v", "libx264", "-c:a", "aac"], "mov": ["-c:v", "mjpeg", "-c:a", "pcm_s16le"], "mkv": ["-c:v", "libx265", "-x265-params", "log-level=error", "-c:a", "libopus"], "webm": ["-c:v", "libvpx-vp9", "-c:a", "libopus"], "avi": ["-c:v", "mpeg4", "-c:a", "libmp3lame"], "mpg": ["-c:v", "mpeg2video", "-c:a", "mp2"], "ts": ["-c:v", "libx264", "-c:a", "aac"], "wmv": ["-c:v", "wmv2", "-c:a", "wmav2"], "flv": ["-c:v", "flv", "-ar", "44100", "-c:a", "libmp3lame"], "ogv": ["-c:v", "libtheora", "-c:a", "libvorbis"]}
def seeds():
    S = W_ / "seeds"; S.mkdir(parents=True, exist_ok=True)
    for e, c in VIDEO.items():
        if not (S / f"v.{e}").exists(): subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=25:d=2", "-f", "lavfi", "-i", "sine=d=2", "-pix_fmt", "yuvj420p" if e == "mov" else "yuv420p", *c, str(S / f"v.{e}")], check=True)
    for p in sorted((T / "audio").iterdir()):
        if p.suffix != ".jpg" and not (S / f"s{p.suffix}").exists(): subprocess.run(["ffmpeg", "-v", "error", "-y", "-t", "2", "-i", str(p), "-map", "0:a", "-c", "copy", str(S / f"s{p.suffix}")], check=True)
    if not (S / "i.psd").exists():
        import test_types as TT; have = {p.suffix for p in S.iterdir()}; TT.D.exists() and any(TT.D.iterdir()) or TT.make()
        for p in sorted(TT.D.glob("[iva].*")):
            if p.suffix not in have and p.suffix[1:] not in TT.RAW[1:]: shutil.copy(p, S / p.name)
        if not list(S.glob("i." + TT.RAW[0])) or (S / ("i." + TT.RAW[0])).stat().st_size > MAX: j = __import__("io").BytesIO(); __import__("PIL.Image").Image.open(T / "photo12.jpg").resize((1600, 1100)).save(j, "JPEG", quality=60); (S / ("i." + TT.RAW[0])).write_bytes(b"II*\x00\x08\x00\x00\x00\x00\x00\x00\x00" + b"\x07" * 900 + j.getvalue() + b"\x05" * 900)
    v = [p for d in (S, T / "formats", T / "readers", T / "orient") if d.exists() for p in sorted(d.iterdir()) if p.is_file() and 0 < p.stat().st_size <= MAX]
    kinds = {}
    for p in v: kinds.setdefault(p.suffix.lower(), []).append((p.suffix.lower(), p.read_bytes()))
    return kinds
ODD = [0, 1, 0x7F, 0x80, 0xFF, 0x7FFF, 0x8000, 0xFFFF, 0x10000, 0x7FFFFFFF, 0x80000000, 0xFFFFFFFF, 0xFFFFFFFE, 60000, 65500]
def damage(i, kinds):
    """The same number gives the same file, whatever else happens. Every kind of file gets the same share."""
    r = random.Random(i); e, b = r.choice(kinds[r.choice(sorted(kinds))]); b = bytearray(b); n = len(b); what = []
    for _ in range(r.choice((1, 1, 1, 2, 3))):
        n = len(b)
        if n < 16: break
        k = r.randrange(8); head = r.random() < .6; at = lambda: r.randrange(min(n, r.choice((64, 512, 4096)))) if head else r.randrange(n); what.append(k)
        if k == 0:
            for _ in range(r.randint(1, 8)): b[at()] ^= 1 << r.randrange(8)
        elif k == 1:
            for _ in range(r.randint(1, 60)): b[at()] = r.randrange(256)
        elif k == 2: del b[r.randrange(1, n):]
        elif k == 3:
            s, w = r.choice(((2, "H"), (4, "I"))); p = min(at(), n - s); b[p:p + s] = struct.pack(r.choice("<>") + w, r.choice(ODD) & (1 << 8 * s) - 1)
        elif k == 4: p = at(); del b[p:p + r.randint(1, 2000)]
        elif k == 5: p = at(); q = b[p:p + r.randint(1, 4000)]; b[p:p] = q * r.randint(1, 5)
        elif k == 6: p = at(); m = min(n - p, r.randint(4, 3000)); b[p:p + m] = r.randbytes(m)
        else: f = r.choice(kinds[r.choice(sorted(kinds))]); p = r.randrange(n); b[p:] = f[1][r.randrange(len(f[1])):][:MAX]
    if r.random() < .04: e = r.choice(sorted(kinds)); what.append(e)
    return e, bytes(b), what
class MEM(C.Structure): _fields_ = [("cb", W.DWORD), ("faults", W.DWORD)] + [(n, C.c_size_t) for n in "peakws ws a b c d pagefile peak private".split()]
def memory(h): m = MEM(); m.cb = C.sizeof(m); C.windll.psapi.GetProcessMemoryInfo(W.HANDLE(h), C.byref(m), m.cb); return m.private / 1e6
def cpu(h): t = [W.FILETIME() for _ in range(4)]; C.windll.kernel32.GetProcessTimes(W.HANDLE(h), *map(C.byref, t)); return sum((x.dwHighDateTime << 32 | x.dwLowDateTime) / 1e7 for x in t[2:])
def worker(n, todo, kinds, w_=1):
    """One app that has to survive them all. Returns what went wrong and the numbers."""
    D = W_ / f"w{n}"; shutil.rmtree(D, ignore_errors=True); D.mkdir(parents=True, exist_ok=True); good = W_ / "seeds" / f"good{n}.png"; good.write_bytes((T / "formats" / "a.png").read_bytes()); since = []; bad, slow, mem, shown, refused, last = [], [], 0, 0, 0, []
    with Hidden(f"Broken{n}-") as h:
        def start(): a = h.app(inst=f"-broken{n}", env={"CLEARPANE_DATA": str(W_ / f"data{n}")}); a.ask("mods none"); a.resize(900, 640); a.ask("set info true"); a.ask("set strip true"); return a
        # Nothing for 25 seconds means that it hangs. Ending it lets the test go on.
        beat = [time.time(), None, False]
        def watch():
            while not beat[2]:
                time.sleep(1)
                if beat[1] and time.time() - beat[0] > 25: beat[0] = time.time(); k.TerminateProcess(beat[1], 0xDEAD)
        threading.Thread(target=watch, daemon=True).start(); a = start(); beat[1] = a.proc.hp
        for i in todo:
            beat[0] = time.time(); (i - todo[0]) // w_ % 200 == 0 and print(f"worker {n}: {i}, {len(bad)} crashes", flush=True)
            e, b, what = damage(i, kinds); p = D / f"{i:06}{e}"; p.write_bytes(b); last.append(p); t = time.time()
            try:
                a.open(p); s = None
                while time.time() - t < 12:
                    q = time.time(); s = a.stats(); q = time.time() - q
                    if q > .5: slow.append((i, e, "answer", round(q, 2)))
                    if s["shown"] == p.name and (s["err"] or s["idle"] or s["anim"] or time.time() - t > 1.5): break
                    time.sleep(.004)
                else: slow.append((i, e, "nothing said", s["shown"]))
                refused += bool(s["err"]); shown += not s["err"]
                if i % 7 == 0: a.wheel(360, 450, 320); time.sleep(.03); a.stats()
                if i % 11 == 0 and not s["err"]: a.key(0x45); time.sleep(.12); a.stats(); a.key(0x52); time.sleep(.05); a.stats(); a.ask("edit") != "null" and a.key(0x1B); time.sleep(.05); a.stats(); [(a.click(x[1] + 10, x[2] + 8), a.stats()) for x in json.loads(a.ask("controls")) if x[0] == "Discard"]
                m = memory(a.proc.hp)
                if m > 2500: slow.append((i, e, "memory", round(m)))
                mem = max(mem, m); since.append(i)
                if len(since) == 25:
                    # A good photo, then silence: whatever still works now never stops.
                    a.open(good); a.wait(lambda s: s["shown"] == good.name, 12); time.sleep(.5); c = cpu(a.proc.hp); time.sleep(.3); c = cpu(a.proc.hp) - c
                    if c > .12: time.sleep(4); c = cpu(a.proc.hp); time.sleep(1); c = cpu(a.proc.hp) - c; c > .3 and (slow.append((since, "busy", round(c, 2))), print("FAIL busy:", since, round(c, 2), flush=True), a.close()); a = start() if c > .3 else a; beat[1] = a.proc.hp
                    since = []
            except (EOFError, OSError):
                code = W.DWORD(); k.WaitForSingleObject(a.proc.hp, 3000); C.windll.kernel32.GetExitCodeProcess(W.HANDLE(a.proc.hp), C.byref(code)); KEEP.mkdir(parents=True, exist_ok=True); [shutil.copy(x, KEEP / x.name) for x in last[-3:] if x.exists()]; bad.append((i, e, what, hex(code.value))); print("FAIL ended:", bad[-1], "(0xdead: it hung)", flush=True); a = start(); beat[1] = a.proc.hp; beat[0] = time.time()
            while len(last) > 5:
                try: last[0].unlink()
                except OSError: pass
                last.pop(0)
        beat[2] = True; a.close()
    shutil.rmtree(D, ignore_errors=True); shutil.rmtree(W_ / f"data{n}", ignore_errors=True)
    return bad, slow, mem, shown, refused
if __name__ == "__main__":
    many, first, w = (int(x) for x in (sys.argv[1:] + ["10000", "0", "3"][len(sys.argv) - 1:])[:3])
    kinds = seeds(); t = time.time(); todo = range(first, first + many)
    if w == 1: r = [worker(first % 1000, todo, kinds)]
    else:
        with ProcessPoolExecutor(w) as x: r = [f.result() for f in [x.submit(worker, n, todo[n::w], kinds, w) for n in range(w)]]
    bad = sum((x[0] for x in r), []); slow = sum((x[1] for x in r), [])
    for s in slow[:25]: print("slow:", s)
    print(f"{many} damaged files of {len(kinds)} kinds in {time.time() - t:.0f} s: {sum(x[3] for x in r)} shown as far as possible, {sum(x[4] for x in r)} refused, {len(bad)} crashes, {len(slow)} slow or large, most memory {max(x[2] for x in r):.0f} MB"); sys.exit(bool(bad))
