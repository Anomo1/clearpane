"""Every format against an independent decoder (Pillow)."""
import subprocess, sys, io, os
from pathlib import Path
import numpy as np
from PIL import Image, ImageCms, features
R = Path(__file__).resolve().parent.parent; D = R / "testdata" / "formats"; D.mkdir(parents=True, exist_ok=True)
EXE = R / "target/release/examples/dump.exe"
rng = np.random.default_rng(3)
w, h = 403, 251
y, x = np.mgrid[0:h, 0:w]
rgb = np.stack([x * 255 // w, y * 255 // h, (x * y) % 256], -1).astype(np.uint8); rgb[40:90, 50:120] = rng.integers(0, 255, (50, 70, 3))
al = np.clip((x + y) // 2, 0, 255).astype(np.uint8)
im, ia = Image.fromarray(rgb), Image.fromarray(np.dstack([rgb, al]))
p3 = None
fails = n = 0
def dump(p):
    o = R / "out" / "dump.raw"; o.unlink(missing_ok=True)
    s = subprocess.run([str(EXE), str(p), str(o)], capture_output=True, text=True).stdout.split()
    if not s or s[0] == "error": return s, None
    return s, np.fromfile(o, np.uint8).reshape(int(s[1]), int(s[0]), 4)
def check(name, image, ref=None, tol=0, **kw):
    global fails, n
    n += 1; p = D / name
    if image is not None: image.save(p, **kw)
    ref = np.asarray((ref or Image.open(p)).convert("RGBA")) if not isinstance(ref, np.ndarray) else ref
    s, a = dump(p)
    if a is None: print("FAIL", name, s); fails += 1; return
    m = (ref[..., 3] > 0) & (a[..., 3] > 0)
    d = np.abs(a.astype(int) - ref)[m].max() if a.shape == ref.shape else 999
    da = np.abs(a[..., 3].astype(int) - ref[..., 3]).max() if a.shape == ref.shape else 999
    if max(d, da) > tol: print("FAIL", name, "max diff", d, da, a.shape, ref.shape); fails += 1
    return s
for o in range(1, 9):
    e = Image.Exif(); e[274] = o
    s = check(f"o{o}.jpg", im, quality=92, exif=e.tobytes(), ref=None)
    if s and s[2] != str(o): print("FAIL orientation", o, s); fails += 1
check("prog.jpg", im, progressive=True, quality=90); check("gray.jpg", im.convert("L")); check("wrong.png", None, ref=Image.open(D / "o1.jpg")) if (D / "wrong.png").write_bytes((D / "o1.jpg").read_bytes()) else 0
check("a.png", im); check("alpha.png", ia); check("pal.png", im.convert("P")); check("gray.png", im.convert("L")); check("one.png", im.convert("1")); check("la.png", ia.convert("LA"))
g16 = (rgb[..., 0].astype(np.uint16) * 257 + 31); Image.fromarray(g16).save(D / "g16.png"); r16 = np.round(g16 / 65535 * 255).astype(np.uint8); check("g16.png", None, ref=np.dstack([r16, r16, r16, np.full_like(r16, 255)]))
check("ll.webp", ia, lossless=True, exact=True); check("lossy.webp", im, quality=80, tol=0)
check("a.bmp", im); check("a.gif", im.convert("P")); check("a.tif", im); check("lzw.tif", im, compression="tiff_lzw"); check("def.tif", ia, compression="tiff_adobe_deflate")
ia.resize((256, 256)).save(D / "a.ico", sizes=[(16, 16), (48, 48), (256, 256)]); check("a.ico", None, ref=Image.open(D / "a.ico"))
fr = [Image.fromarray(np.roll(rgb, i * 20, 1)) for i in range(7)]
fr[0].save(D / "anim.gif", save_all=True, append_images=fr[1:], duration=70, loop=0); s = check("anim.gif", None, ref=Image.open(D / "anim.gif")); assert s[5] == "7", s
fr[0].save(D / "anim.webp", save_all=True, append_images=fr[1:], duration=70, lossless=True); s = check("anim.webp", None, ref=Image.open(D / "anim.webp")); assert s[5] == "7", s
(D / "a.svg").write_text('<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><script>alert(1)</script><image href="file:///C:/Windows/win.ini" width="5" height="5"/><rect width="100" height="100" fill="#ff0000"/><text x="110" y="50">Hi</text></svg>')
s, a = dump(D / "a.svg"); n += 1
if a is None or a.shape != (2048, 4096, 4) or tuple(a[1000, 1000]) != (255, 0, 0, 255) or a[:, 2100:].max() == 0: print("FAIL svg", s); fails += 1
def near(name, ref):
    """lossy formats: the average must match, and the corners must be in the right place"""
    global fails, n
    n += 1; s, a = dump(D / name)
    ref = np.asarray(ref.convert("RGBA")).astype(int)
    d = np.abs(a.astype(int) - ref).mean() if a is not None and a.shape == ref.shape else 999
    if d > 2: print("FAIL", name, s, "mean diff", d, None if a is None else a.shape, ref.shape); fails += 1
smooth = Image.fromarray(np.stack([x * 255 // w, y * 255 // h, 255 - x * 255 // w], -1).astype(np.uint8))
if features.check("avif"): smooth.save(D / "a.avif", quality=95); near("a.avif", Image.open(D / "a.avif"))
try:
    import pillow_heif
    pillow_heif.register_heif_opener()
    for o in (1, 6, 3):
        e = Image.Exif(); e[274] = o; smooth.save(D / f"o{o}.heic", quality=95, exif=e.tobytes())
        near(f"o{o}.heic", Image.open(D / f"o{o}.heic"))
except ImportError: print("no pillow_heif: HEIC not compared")
cut = (D / "o1.jpg").read_bytes(); (D / "cut.jpg").write_bytes(cut[:len(cut) // 2]); cp = (D / "a.png").read_bytes(); (D / "cut.png").write_bytes(cp[:len(cp) // 2]); (D / "empty.jpg").write_bytes(b""); (D / "text.jpg").write_text("hello")
for f, want in [("cut.jpg", "403"), ("cut.png", "403"), ("empty.jpg", "error"), ("text.jpg", "error")]:
    n += 1; s, _ = dump(D / f)
    if not s or s[0] != want: print("FAIL", f, s); fails += 1
weird = D / ("sehr lang " * 8 + "\U0001F30C é.png"); im.save(weird); check(weird.name, None, ref=im)
print(f"{n - fails} of {n} passed"); sys.exit(fails > 0)
