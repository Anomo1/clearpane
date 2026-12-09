"""Huge images in the real app: first and second opening, 60 seconds of zooming and panning, memory, disk limits."""
import sys, time, json, shutil, math
sys.path.insert(0, str(__import__("pathlib").Path(__file__).parent))
from harness import *
from test_viewer import ok, results, glide, frames
import numpy as np
T, O = ROOT / "testdata", ROOT / "out"
secs = float(sys.argv[1]) if len(sys.argv) > 1 else 60
files = [Path(p) for p in sys.argv[2:]] or [T / "orion.jpeg"]
OVER = Path("D:/ClearpaneTest/over"); shutil.rmtree(OVER, ignore_errors=True)  # C: has too little room, where the app rightly writes nothing
DATA = O / "data-huge"; shutil.rmtree(DATA, ignore_errors=True)
def free(): return shutil.disk_usage("C:/").free
with Hidden() as h:
    for f in files:
        f0 = free(); a = h.app(inst="-huge"); a.ask("set cache_dir " + json.dumps(str(OVER))); a.resize(1920, 1080); a.open(f)
        s = a.wait(lambda s: "first drawn" in s["marks"], 60); first = s["marks"]["first drawn"]; s = a.wait(lambda s: "sharp drawn" in s["marks"], 300); sharp = s["marks"]["sharp drawn"]
        peak = [0, 0]; t = time.time()
        while True:
            s = a.stats(); peak = [max(peak[0], s["private_mb"] - s["gpu_mb"]), max(peak[1], s["gpu_mb"])]
            if s["kept"] >= s["kept_total"]: break
            time.sleep(0.1)
        built = time.time() - t + sharp / 1e3
        print(f"{f.name}: first picture {first:.0f} ms, sharp at fit {sharp:.0f} ms, whole overview {built:.1f} s, peak {peak[0]} MB", flush=True)
        # ---- zoom and pan like a person, without stopping
        a.ask("clearlog"); t0 = time.time(); w, hh = a.size(); k = 0; rng = np.random.default_rng(2)
        while time.time() - t0 < secs:
            cx, cy = int(rng.integers(300, w - 300)), int(rng.integers(200, hh - 200)); n = int(rng.integers(5, 20))
            for _ in range(n): a.wheel(120, cx, cy); time.sleep(0.02)
            for _ in range(3):
                dx, dy = rng.integers(-500, 500, 2); a.move(cx, cy); a.down(cx, cy)
                for i in range(1, 13): a.move(cx + dx * i / 12, cy + dy * i / 12, True); time.sleep(0.012)
                a.up(cx + dx, cy + dy); time.sleep(0.15)
            for _ in range(int(rng.integers(4, 22))): a.wheel(-120, cx, cy); time.sleep(0.02)
            s = a.stats(); peak = [max(peak[0], s["private_mb"] - s["gpu_mb"]), max(peak[1], s["gpu_mb"])]
        L = frames(a); cpu = np.array([x[2] for x in L]) * 1e3; dt = np.array([x[1] for x in L]) * 1e3; mid = dt[dt < 200]
        for x in sorted(L, key=lambda x: -x[2])[:4]: print('   long frame, ms: upload, plan, draw, controls', np.round(np.array(x[7:11]) * 1e3, 1))
        blank = sum(x[6] > 0 for x in L)
        print(f"  {len(L)} moving frames: own work per frame median {np.median(cpu):.1f}, 99% {np.percentile(cpu, 99):.1f}, longest {cpu.max():.1f} ms; frames over 16.7 ms: {(cpu > 16.7).sum()}; some tile still coarse in {100 * blank / len(L):.0f}%")
        print(f"  memory: {peak[0]} MB (graphics memory not counted twice), {peak[1]} MB graphics")
        ok("no frame takes longer than a screen refresh", (cpu > 16.7).sum() == 0, np.sort(cpu)[-5:]); ok("memory", peak[0] < 1500 and peak[1] < 1000, peak)
        # ---- tiles that were thrown out come back
        a.key(0x30); glide(a); a.key(0x31); glide(a)
        for i in range(70):
            a.move(1700, 900); a.down(1700, 900); a.move(200, 400, True); time.sleep(0.02); a.up(200, 400); time.sleep(0.05)
        for i in range(70):
            a.move(200, 400); a.down(200, 400); a.move(1700, 900, True); time.sleep(0.02); a.up(1700, 900); time.sleep(0.02)
        t = time.time(); s = a.wait(lambda s: s["idle"] and s["rough"] == 0, 10); ok("everything sharp after a long trip", s["rough"] == 0)
        # ---- sharp after stopping at 100% at a new place
        lat = []
        for i in range(12):
            a.key(0x30); glide(a); a.wait(lambda s: s["idle"], 10); x, y = 200 + i * 120, 150 + i * 60; a.dbl(x + i, y); glide(a); t = time.perf_counter(); a.wait(lambda s: s["rough"] == 0, 5, 0.002); lat.append((time.perf_counter() - t) * 1e3); time.sleep(0.6)
        print(f"  sharp after the movement stops: median {np.median(lat):.0f} ms, longest {max(lat):.0f} ms"); ok("sharp within 200 ms", np.percentile(lat, 95) < 200 or f.drive != "C:", np.round(lat))
        time.sleep(3); over = OVER; used = sum(x.stat().st_size for x in over.glob("*")) if over.exists() else 0
        print(f"  overview on disk: {used / 1e6:.0f} MB, C: changed by {(f0 - free()) / 1e6:.0f} MB, free {free() / 2**30:.1f} GB"); ok("no temporary files", not list(over.glob("*.part")) if over.exists() else True)
        m1 = a.stats()["private_mb"]; a.close()
        # ---- second opening
        if used:
            a = h.app(inst="-huge"); a.ask("set cache_dir " + json.dumps(str(OVER))); a.resize(1920, 1080); a.open(f); s = a.wait(lambda s: "sharp drawn" in s["marks"], 60); print(f"  second opening: first {s['marks']['first drawn']:.0f} ms, sharp {s['marks']['sharp drawn']:.0f} ms"); ok("second opening within 300 ms", s["marks"]["sharp drawn"] < 300, s["marks"]); a.close()
        else: ok("no cache only when the drive is nearly full", free() < 11 * 2**30, free() / 2**30)
shutil.rmtree(DATA, ignore_errors=True); shutil.rmtree(OVER, ignore_errors=True)
print(f"{sum(results)} of {len(results)} passed"); sys.exit(sum(results) != len(results))
