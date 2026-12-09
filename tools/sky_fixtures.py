"""python tools/sky_fixtures.py [case4 ...]: saves real catalogue answers (all cases, or only the named ones) for the three Fornax A test pixels into crates/core/tests/sky/, so the sky rule is tested offline.
Uses the same queries as crates/core/src/sky/net.rs (urls are printed by `cargo run -p cp-core --example skyurls`)."""
import subprocess, sys, time, urllib.request
from pathlib import Path
ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "crates" / "core" / "tests" / "sky"
OUT.mkdir(parents=True, exist_ok=True)
lines = subprocess.run(["cargo", "run", "-q", "--release", "-p", "cp-core", "--example", "skyurls"], cwd=ROOT, capture_output=True, text=True, check=True).stdout.split("\n")
bad = 0
for l in lines:
    if not l.strip(): continue
    name, urls = l.split(" ", 1)
    if len(sys.argv) > 1 and not name.startswith(tuple(sys.argv[1:])): continue
    for i in range(6):
        url = urls.split("|")[i % len(urls.split("|"))]
        try:
            b = urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": "Clearpane"}), timeout=30).read()
            try: t = b.decode("utf8")
            except UnicodeDecodeError: t = b.decode("latin1")
            if name.endswith("ned") and "|" not in t: raise RuntimeError("no rows")
            (OUT / f"{name}.txt").write_text(t, encoding="utf8", newline="\n"); break
        except Exception as e:
            err = e; time.sleep(2)
    else:
        print("FAIL", name, err); bad += 1
print("fixtures", "failed" if bad else "ok", bad)
