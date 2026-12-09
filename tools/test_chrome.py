"""Do the files that tools/test_film.py exported play in real Chrome? Headless, nothing appears on the screen."""
import sys, json
from pathlib import Path
from playwright.sync_api import sync_playwright
D = Path(__file__).parent.parent / "out" / "film"; bad = 0
JS = """async ([kind, src]) => { const v = document.createElement(kind); v.src = src; v.muted = false; document.body.append(v); await new Promise((r, j) => { v.oncanplaythrough = r; v.onerror = () => j(new Error('error ' + v.error.code + ' ' + v.error.message)); setTimeout(() => j(new Error('timeout')), 15000); }); const c = v.captureStream ? v.captureStream() : null; await v.play(); await new Promise(r => setTimeout(r, 700)); const t = v.currentTime; v.pause(); const q = v.getVideoPlaybackQuality ? v.getVideoPlaybackQuality().totalVideoFrames : 0; return { dur: v.duration, at: t, w: v.videoWidth, h: v.videoHeight, frames: q, sound: v.webkitAudioDecodedByteCount, tracks: c ? c.getAudioTracks().length : -1 }; }"""
with sync_playwright() as p:
    b = p.chromium.launch(channel="chrome", headless=True, args=["--autoplay-policy=no-user-gesture-required", "--mute-audio", "--allow-file-access-from-files"]); page = b.new_page(); (D / "x.html").write_text("<body></body>"); page.goto((D / "x.html").as_uri())
    for n in ["cut.mp4", "fast.mp4", "turn.mp4", "look.mp4", "phone.mp4", "under1.mp4", "x.m4a", "y.mp3", "y.wav", "y.flac", "y.opus", "y.m4a"]:
        try: r = page.evaluate(JS, ["video" if n.endswith("mp4") else "audio", (D / n).as_uri()]); good = r["at"] > .3 and r["sound"] > 1000 and (not n.endswith("mp4") or r["frames"] > 5)
        except Exception as e: r, good = str(e).splitlines()[0], False
        bad += not good; good or print("FAIL", n, r)
    b.close(); (D / "x.html").unlink()
print(f"Chrome plays {12 - bad} of 12"); sys.exit(bad)
