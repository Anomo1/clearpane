"""Clearpane Redshift: "What is this?" on the real Fornax A crop from T:, the three known pixels, the menu, the cache, small windows.
Needs the internet and T:. Prints only failures, numbers and a total.  python tools/test_sky.py [picture]"""
import sys, time, json, shutil
sys.path.insert(0, str(__import__("pathlib").Path(__file__).parent))
from harness import *
from test_viewer import ctl
results = []
def ok(cond, info=""):
    results.append(bool(cond))
    if not cond: print("FAIL", info, flush=True)

FORNAX = Path("T:/Roman Space Telescope/First Images 2026-12-07/Fornax A")
PIC = Path(sys.argv[1]) if len(sys.argv) > 1 else FORNAX / "Fornax A - Full Res (For Print) Cropped, 28634 x 13289.tif"
OUT = ROOT / "out" / "sky"
CASES = [((2219, 5560), "NGC 1316A", ["NGC 1316B", "AM 0321-370"]), ((26697, 797), "HD 20914", []), ((13867, 9473), "SSTSL2 J032310.41-371558.0", [])]


sys.stdout.reconfigure(encoding="utf-8")


def sky(a): return json.loads(a.ask("sky"))


def until(a, f, t):
    e = time.time() + t
    while time.time() < e:
        s = sky(a)
        if f(s): return s
        time.sleep(0.1)
    return sky(a)


def answered(s): q = s.get("question") or {}; return bool(q.get("answer")) or len(q.get("got", [])) == 7


def main():
    shutil.rmtree(OUT, ignore_errors=True); OUT.mkdir(parents=True)
    shutil.rmtree(ROOT / "out" / "data-sky", ignore_errors=True)
    with Hidden() as h:
        a = h.app(inst="-sky")
        a.resize(1400, 900)
        t0 = time.time()
        a.open(PIC)
        a.wait(lambda s: s["shown"] == PIC.name, 120)
        s = until(a, lambda s: s["tags"] not in ("unknown", "reading"), 60)
        ok(s["tags"] == "found", f"tags {s['tags']}")
        s = until(a, lambda s: isinstance(s["placing"], dict), 1800)
        p = s["placing"]
        print(f"placed after {time.time() - t0:.0f} s: {json.dumps(p)}")
        ok("k" in p, f"placing {p}")
        if "k" in p:
            ok(abs(p["k"] - 1) < 1e-9 and abs(p["ox"] - 188.8) <= 3 and abs(p["oy"] - 3295.2) <= 3, f"offset {p}")
        for i, ((x, y), name, near) in enumerate(CASES, 1):
            t = time.time()
            a.ask(f"skyat {x} {y}")
            s = until(a, answered, 60)
            first = time.time() - t
            s = until(a, lambda s: len(s["question"]["got"]) == 7, 60)
            q = s["question"]
            m = (q.get("answer") or {}).get("main") or {}
            names = m.get("names", [])
            print(f"case {i} ({x},{y}): {names[:3]} | {m.get('kind')} | {m.get('how')} {m.get('sep', 0):.2f}\" | answer after {first:.1f} s | " + ", ".join(f"{g['ask']}:{g['rows'] if g['error'] is None else 'ERR ' + g['error']}" for g in q["got"]))
            ok(name in names, f"case {i}: expected {name}, got {names} {json.dumps(q)[:600]}")
            nn = (q.get("answer") or {}).get("near", [])
            for n in near: ok(any(x.startswith(n) for x in nn), f"case {i}: {n} not nearby: {nn}")
            ok(s["open"], f"case {i}: panel not open")
            a.save(OUT / f"case{i}.png")
            print("   ", " / ".join(f"{k}: {v}" for k, v in q["words"]))
        # Asked again: everything from the cache, at once.
        t = time.time(); a.ask("skyat 2219 5560"); s = until(a, answered, 10)
        good = [g for g in s["question"]["got"] if g["error"] is None]
        ok(all(g["cached"] for g in good) and (time.time() - t < 1.5 or len(good) < 7), f"second ask not from cache: {time.time() - t:.2f} s {json.dumps(s['question']['got'])}")
        # The right click menu offers it, and choosing it asks about that spot.
        a.ask("skyat 1 1")
        w, hh = a.size()
        a.rclick(w // 4, hh // 2); time.sleep(0.4)
        c = ctl(a, "What is this?")
        ok(c is not None, "no 'What is this?' in the right click menu")
        if c:
            a.click(c[1] + c[3] / 2, c[2] + c[4] / 2); time.sleep(0.3)
            s = sky(a); q = s.get("question") or {}
            ok(s["open"] and (q.get("x"), q.get("y")) != (1, 1), f"menu entry did not ask about the clicked spot: {q.get('x')},{q.get('y')}")
        # Small windows: the panel lies over the picture and nothing leaves the window.
        a.ask("skyat 2219 5560"); until(a, answered, 10)
        for (ww, wh) in [(900, 600), (375, 700)]:
            a.resize(ww, wh); time.sleep(0.6); a.stats()
            cw, ch = a.size()
            out = [c for c in json.loads(a.ask("controls")) if c[1] < -1 or c[2] < -1 or c[1] + c[3] > cw + 1]
            ok(not out, f"{ww}x{wh}: controls outside the window: {out[:3]}")
            ok(sky(a)["open"], f"{ww}x{wh}: panel closed")
            a.save(OUT / f"small_{ww}x{wh}.png")
        st = a.stats()
        ok(not st["err"], f"error shown: {st['err']}")
        # Iota Orionis in the Orion Nebula: a star called by its own name, never by the nebula around it, and no raw SIMBAD names.
        a.resize(1400, 900)
        orion = Path("T:/Roman Space Telescope/First Images 2026-12-07/Orion Nebula/Orion Nebula - 50 pct Res, 27660 x 28922.jpg")
        a.open(orion); a.wait(lambda s: s["shown"] == orion.name, 300)
        s = until(a, lambda s: isinstance(s["placing"], dict), 120)
        a.ask("skyat 9759 21434"); s = until(a, lambda s: len((s.get("question") or {}).get("got", [])) == 7, 90)
        q = s["question"]; m = (q.get("answer") or {}).get("main") or {}
        words = dict((k, v) for k, v in q["words"])
        print(f"iota Ori: {m.get('names', [])[:4]} | {m.get('kind')} | {words.get('Distance')} | {words.get('Where')} | near {q['answer']['near'][:4] if q.get('answer') else None}")
        ok(m.get("names", [""])[0] == "Iota Orionis", f"Iota Orionis heading: {m.get('names')}")
        ok(not any(n.startswith(("*", "V*", "NAME ")) for n in m.get("names", []) + q["answer"]["near"]) and not any("NGC" in n for n in m.get("names", [])), f"raw names: {m.get('names')} {q['answer']['near']}")
        ok("roughly" in (words.get("Distance") or ""), f"distance: {words.get('Distance')}")
        a.save(OUT / "iota_ori.png")
        # Clicking a nearby row: the view glides to it, zoomed in, the panel shows it, Back returns.
        near = q["answer"]["near"]; spots = q["spots"]
        ok("Iota Orionis B" in near, f"no Iota Orionis B nearby: {near}")
        if "Iota Orionis B" in near:
            i = near.index("Iota Orionis B"); before = sky(a)["question"]["view"]
            a.ask(f"skygo {i}"); time.sleep(1.2)
            s = sky(a); v = s["question"]["view"]; sp = spots[i]
            print(f"   go to Iota Orionis B: spot {sp}, view centre {v[1]:.0f},{v[2]:.0f} at {v[0]:.2f}x (was {before[0]:.3f}x), focus {s['question']['focus']}")
            ok(sp and abs(v[1] - sp[0]) < 3 and abs(v[2] - sp[1]) < 3 and v[0] >= 0.5, f"view did not land on it: {v} {sp}")
            ok(s["question"]["focus"] == "Iota Orionis B" and dict(s["question"]["words"]).get("Where", "").endswith("from Iota Orionis"), f"panel: {s['question']['focus']} {s['question']['words']}")
            g = a.grab(); cx, cy = (a.size()[0] - 300) // 2, a.size()[1] // 2  # the panel takes 300 px on the right
            box = g[cy - 12:cy + 13, cx - 12:cx + 13]
            ok(box.max() > 180, f"no star under the ring: brightest {box.max()}")
            # the ring: accent colour (#b5d6f2) on a circle of 18 px around the centre
            import numpy as np
            yy, xx = np.mgrid[-24:25, -24:25]; on = np.abs(np.hypot(xx, yy) - 18) < 1.5
            ring_px = g[cy - 24:cy + 25, cx - 24:cx + 25][on].astype(int)
            near_accent = (np.abs(ring_px - [181, 214, 242]).max(axis=1) < 40).mean()
            print(f"   ring: {near_accent:.0%} of the circle in the accent colour")
            ok(near_accent > 0.3, f"no ring around the object ({near_accent:.0%})")
            a.save(OUT / "iota_ori_b.png")
            ok(ctl(a, "Back to Iota Orionis") is not None, "no Back button")
            a.ask("skyback"); time.sleep(1.2); s = sky(a); v = s["question"]["view"]
            ok(s["question"]["focus"] is None and abs(v[0] - before[0]) < 1e-6 and abs(v[1] - before[1]) < 2 and abs(v[2] - before[2]) < 2, f"Back did not return: {v} vs {before}")
            # The row is a button with a hover ring; a row outside the picture is grey with a tooltip.
            c = ctl(a, f"Show Iota Orionis B on the picture"); ok(c is not None, "row is not a button")
            if c: a.move(c[1] + 20, c[2] + 10); time.sleep(0.3); a.save(OUT / "iota_ori_hover.png")
            # Narrow window: the panel lies over the picture, the star must land in the part left of it.
            a.resize(700, 800); time.sleep(0.5); a.ask(f"skygo {i}"); time.sleep(1.2)
            w2, h2 = a.size(); g = a.grab(); cx = (w2 - 300) // 2; box = g[h2 // 2 - 12:h2 // 2 + 13, cx - 12:cx + 13]
            ok(box.max() > 180, f"narrow: no star left of the panel: brightest {box.max()}")
            a.save(OUT / "iota_ori_b_narrow.png"); a.ask("skyback"); a.resize(1400, 900)
        # A photo without sky tags: no entry, the panel says why.
        a.resize(1400, 900)
        a.open(ROOT / "testdata" / "photo12.jpg"); a.wait(lambda s: s["shown"] == "photo12.jpg", 30)
        s = until(a, lambda s: s["tags"] not in ("unknown", "reading"), 10)
        ok(s["tags"] == "none", f"photo tags {s['tags']}")
        a.rclick(500, 400); time.sleep(0.4)
        ok(ctl(a, "What is this?") is None, "'What is this?' offered on a photo without sky tags")
        a.save(OUT / "no_tags.png")
        a.close()
    print(f"sky: {sum(results)} of {len(results)} checks passed")


if __name__ == "__main__":
    main()
