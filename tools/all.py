"""Runs every suite one after the other and prints only what failed. Full output: out/all_<name>.txt"""
import subprocess, sys, time
from pathlib import Path
root = Path(__file__).resolve().parent.parent
SUITES = ["cargo", "test_viewer", "test_media", "test_media2", "test_panels", "test_formats", "test_readers", "test_editor", "test_marks", "test_film", "test_wishes", "test_types", "test_grid", "test_lang", "test_windows"]
for s in sys.argv[1:] or SUITES:
    t = time.time()
    cmd = ["cargo", "test", "--release"] if s == "cargo" else [sys.executable, f"tools/{s}.py"]
    try:
        r = subprocess.run(cmd, cwd=root, capture_output=True, text=True, encoding="utf8", errors="replace", timeout=2400)
        out, code = r.stdout + r.stderr, r.returncode
    except subprocess.TimeoutExpired as e: out, code = (e.stdout or b"").decode("utf8", "replace") if isinstance(e.stdout, bytes) else str(e.stdout), "TIMEOUT"
    (root / f"out/all_{s}.txt").write_text(out, "utf8")
    lines = out.splitlines()
    bad = [l[:260] for l in lines if any(w in l for w in ("FAIL", "Traceback", "Error", "panicked", "test result"))]
    print(f"== {s}: exit {code}, {time.time() - t:.0f} s: {lines[-1][:160] if lines else ''}", *bad[:14], sep="\n  ", flush=True)
