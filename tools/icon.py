"""Draws the app icon: a clear pane lifted off a darker one, with the one spot you look at."""
from PIL import Image, ImageDraw, ImageFilter
from pathlib import Path
R = Path(__file__).resolve().parent.parent / "crates/app/res"; R.mkdir(exist_ok=True)
def draw(n):
    s = 8; N = n * s; im = Image.new("RGBA", (N, N), (0, 0, 0, 0)); u = N / 32
    def rr(b, r, **k): l = Image.new("RGBA", (N, N), (0, 0, 0, 0)); ImageDraw.Draw(l).rounded_rectangle([v * u for v in b], r * u, **k); return l
    small = n <= 24
    im.alpha_composite(rr((1, 1, 31, 31), 7, fill=(23, 24, 26, 255)))                      # the dark window
    im.alpha_composite(rr((1, 1, 31, 31), 7, outline=(70, 74, 80, 255), width=int(max(1, (.8 if small else .5) * u))))
    a, b = (6, 6, 26, 26), 3.4
    im.alpha_composite(rr(a, b, fill=(181, 214, 242, 255)))                                 # the pane, morning blue
    d = ImageDraw.Draw(im); m = Image.new("L", (N, N), 0); ImageDraw.Draw(m).rounded_rectangle([v * u for v in a], b * u, fill=255)
    l = Image.new("RGBA", (N, N), (0, 0, 0, 0)); ImageDraw.Draw(l).polygon([(a[0] * u, a[3] * u), (a[0] * u, 19 * u), (19 * u, a[1] * u), (a[2] * u, a[1] * u), (a[2] * u, 12 * u), (12 * u, a[3] * u)], fill=(255, 255, 255, 120)); k = Image.new("RGBA", (N, N), (0, 0, 0, 0)); k.paste(l, (0, 0), m); im.alpha_composite(k)  # light across it
    return im.resize((n, n), Image.LANCZOS)
S = [16, 20, 24, 32, 40, 48, 64, 128, 256]; I = [draw(n) for n in S]; I[-1].save(R / "clearpane.ico", sizes=[(n, n) for n in S], append_images=I[:-1]); I[-1].save(R / "clearpane.png")
W = Image.new("RGB", (760, 300), (240, 240, 240)); W.paste((32, 32, 32), (380, 0, 760, 300)); x = 8
for o in (0, 380):
    x = 8 + o
    for n, i in zip(S, I):
        if n in (16, 24, 32, 48, 128): W.paste(i, (x, 20), i); x += n + 12
W.save(R.parent.parent.parent / "out/icon.png")
