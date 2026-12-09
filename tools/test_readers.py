"""Every reader for huge files: many small files with all structures against Pillow, then random tiles of real gigapixel files."""
import sys, subprocess, struct, zlib
from pathlib import Path
import numpy as np
from PIL import Image
Image.MAX_IMAGE_PIXELS = None
R = Path(__file__).resolve().parent.parent; D = R / "testdata" / "readers"; D.mkdir(parents=True, exist_ok=True)
DUMP = R / "target/release/examples/dump.exe"
import tifffile
rng = np.random.default_rng(5); w, h = 1237, 777
y, x = np.mgrid[0:h, 0:w]
rgb = np.stack([x * 255 // w, y * 255 // h, (x // 3 + y // 5) % 256], -1).astype(np.uint8); rgb[100:200, 300:500] = rng.integers(0, 255, (100, 200, 3), np.uint8)
a8 = np.clip((x + y) // 4, 1, 255).astype(np.uint8); r16 = (rgb.astype(np.uint16) * 257 - (rgb > 3).astype(np.uint16) * 77).astype(np.uint16)
to8 = lambda v: ((v.astype(np.uint32) * 255 + 32895) >> 16).astype(np.uint8)
n = fails = 0
def check(name, ref, tol=0):
    global n, fails
    n += 1; o = R / "out/dump.raw"; o.unlink(missing_ok=True)
    s = subprocess.run([str(DUMP), str(D / name), str(o)], capture_output=True, text=True).stdout.split()
    if not s or s[0] == "error": print("FAIL", name, " ".join(s)); fails += 1; return
    a = np.fromfile(o, np.uint8).reshape(int(s[1]), int(s[0]), 4)
    if ref.ndim == 2: ref = np.stack([ref] * 3, -1)
    if ref.shape[2] == 3: ref = np.dstack([ref, np.full(ref.shape[:2], 255, np.uint8)])
    d = np.abs(a.astype(int) - ref).max() if a.shape == ref.shape else 999
    if d > tol: print("FAIL", name, "max diff", d, a.shape, ref.shape); fails += 1
def tif(name, arr, ref, tol=0, **kw): tifffile.imwrite(D / name, arr, **kw); check(name, ref, tol)
P = dict(photometric="rgb")
for c in (None, "lzw", "zlib", "packbits"):
    for rps in (1, 3, 128, 777): tif(f"{c}_{rps}.tif", rgb, rgb, compression=c, rowsperstrip=rps, **P)
    if c in ("lzw", "zlib"):
        tif(f"{c}_p.tif", rgb, rgb, compression=c, predictor=True, rowsperstrip=12, **P); tif(f"{c}_p16.tif", r16, to8(r16), compression=c, predictor=True, rowsperstrip=50, **P)
        tif(f"{c}_big.tif", rgb, rgb, compression=c, predictor=True, bigtiff=True, byteorder=">", **P); tif(f"{c}_16be.tif", r16, to8(r16), compression=c, predictor=True, byteorder=">", tile=(256, 128), **P)
    tif(f"{c}_tile.tif", rgb, rgb, compression=c, tile=(256, 256), **P); tif(f"{c}_16.tif", r16, to8(r16), compression=c, **P); tif(f"{c}_g.tif", rgb[..., 0], rgb[..., 0], compression=c, photometric="minisblack"); tif(f"{c}_inv.tif", rgb[..., 0], 255 - rgb[..., 0], compression=c, photometric="miniswhite")
    tif(f"{c}_a.tif", np.dstack([rgb, a8]), np.dstack([rgb, a8]), compression=c, extrasamples=["unassalpha"], **P); tif(f"{c}_pl.tif", rgb.transpose(2, 0, 1), rgb, compression=c, planarconfig="separate", **P)
    Image.fromarray(rgb).quantize(200).save(D / f"{c}_pal.tif", compression={None: None, "lzw": "tiff_lzw", "zlib": "tiff_adobe_deflate", "packbits": "packbits"}[c]); check(f"{c}_pal.tif", np.asarray(Image.open(D / f"{c}_pal.tif").convert("RGB")))
Image.fromarray(rgb).convert("1").save(D / "bit.tif", compression="packbits"); check("bit.tif", np.asarray(Image.open(D / "bit.tif").convert("RGB")))
Image.fromarray(rgb).convert("1").save(D / "fax.tif", compression="group4"); check("fax.tif", np.asarray(Image.open(D / "fax.tif").convert("RGB")))
tifffile.imwrite(D / "jpeg.tif", rgb, compression="jpeg", tile=(256, 256), **P); check("jpeg.tif", tifffile.imread(D / "jpeg.tif"), 4)
im = Image.fromarray(rgb); im.save(D / "jt.tif", compression="jpeg", quality=95); check("jt.tif", np.asarray(Image.open(D / "jt.tif").convert("RGB")), 3)
# ---- large PNG and progressive JPEG, through the gigapixel readers
W, H = 10400, 10000
big = np.tile(rgb, (13, 9, 1))[:H, :W].copy(); big[5000:5100, 7000:7100] = (9, 200, 77)
def png(name, arr, ct, bits):
    raw = arr.astype(">u2").tobytes() if bits == 16 else arr.tobytes(); L = len(raw) // len(arr); body = bytearray(); prev = bytes(L)
    z = zlib.compressobj(1); out = []
    bpp = L // arr.shape[1]
    for i in range(len(arr)):
        row = np.frombuffer(raw[i * L:(i + 1) * L], np.uint8); f = i % 5; up = np.frombuffer(prev, np.uint8); left = np.concatenate([np.zeros(bpp, np.uint8), row[:-bpp]]); ul = np.concatenate([np.zeros(bpp, np.uint8), up[:-bpp]])
        if f == 0: p = np.zeros_like(row)
        elif f == 1: p = left
        elif f == 2: p = up
        elif f == 3: p = ((left.astype(int) + up) // 2).astype(np.uint8)
        else: a_, b_, c_ = left.astype(int), up.astype(int), ul.astype(int); e = a_ + b_ - c_; pa, pb, pc = abs(e - a_), abs(e - b_), abs(e - c_); p = np.where((pa <= pb) & (pa <= pc), a_, np.where(pb <= pc, b_, c_)).astype(np.uint8)
        out.append(z.compress(bytes([f]) + (row - p).tobytes())); prev = raw[i * L:(i + 1) * L]
    d = b"".join(out) + z.flush(); ch = lambda t, b: struct.pack(">I", len(b)) + t + b + struct.pack(">I", zlib.crc32(t + b))
    (D / name).write_bytes(b"\x89PNG\r\n\x1a\n" + ch(b"IHDR", struct.pack(">IIBBBBB", arr.shape[1], arr.shape[0], bits, ct, 0, 0, 0)) + b"".join(ch(b"IDAT", d[i:i + 77777]) for i in range(0, len(d), 77777)) + ch(b"IEND", b""))
png("big.png", big, 2, 8); check("big.png", big)
ga = np.dstack([big[..., 0], np.maximum(big[..., 1], 1)]); png("ga.png", ga, 4, 8); check("ga.png", np.dstack([ga[..., 0]] * 3 + [ga[..., 1]]))
g16 = big[..., 0].astype(np.uint16) * 257; png("g16.png", g16[:, :, None], 0, 16); check("g16.png", big[..., 0])
Image.fromarray(big).save(D / "prog.jpg", progressive=True, quality=90); check("prog.jpg", np.asarray(Image.open(D / "prog.jpg")))
for f in ("big.png", "ga.png", "g16.png", "prog.jpg"): (D / f).unlink()
print(f"{n - fails} of {n} passed"); sys.exit(fails > 0)
