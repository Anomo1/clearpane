"""Does every kind of file open that Clearpane says it opens? Makes one of each with the full ffmpeg of this PC, Pillow or by hand. Says what it could not make. Prints only failures, what is missing and a total."""
import sys, time, shutil, subprocess, struct
sys.path.insert(0, str(__import__("pathlib").Path(__file__).parent))
from harness import *
from test_viewer import ok, results
import numpy as np
from PIL import Image
D = Path(r"D:/ClearpaneTest/types"); W_, H_ = 320, 180
src = (ROOT / "crates/core/src/decode.rs").read_text("utf8"); lst = lambda n: __import__("re").findall(r'"([^"]+)"', next(l for l in src.splitlines() if l.startswith(f"pub const {n}:")).split("=", 1)[1])
IMAGE, VIDEO, AUDIO, RAW = (lst(n) for n in ("IMAGE_EXT", "VIDEO_EXT", "AUDIO_EXT", "RAW_EXT"))
def ff(name, *a, pic=False):
    p = D / name; r = subprocess.run(["ffmpeg", "-v", "error", "-y", *map(str, a), str(p)], capture_output=True, text=True, timeout=60)
    if r.returncode or not p.exists() or p.stat().st_size < 20: p.unlink(missing_ok=True); return False
    return True
def make():
    shutil.rmtree(D, ignore_errors=True); D.mkdir(parents=True); y, x = np.mgrid[0:H_, 0:W_]; a = np.stack([x * 255 // W_, y * 255 // H_, np.full((H_, W_), 80)], 2).astype(np.uint8); im = Image.fromarray(a); im.save(D / "src.png"); s = D / "src.png"; made = {}
    # ---- pictures
    enc = {"tga": "targa", "icb": "targa", "vda": "targa", "vst": "targa", "jp2": "jpeg2000", "j2k": "jpeg2000", "j2c": "jpeg2000", "jpc": "jpeg2000", "jpf": "jpeg2000", "jpx": "jpeg2000", "jls": "jpegls", "pcx": "pcx", "ppm": "ppm", "pnm": "ppm", "pgm": "pgm", "pbm": "pbm", "pam": "pam", "pfm": "pfm", "qoi": "qoi", "sgi": "sgi", "rgba": "sgi", "bw": "sgi", "ras": "sunrast", "sun": "sunrast", "xbm": "xbm", "xwd": "xwd", "fits": "fits", "fit": "fits", "fts": "fits", "dpx": "dpx", "exr": "exr", "hdr": "hdr", "rgbe": "hdr", "wbmp": "wbmp", "jxl": "libjxl", "apng": "apng"}
    for e, c in enc.items(): ff(f"i.{e}", "-i", s, "-frames:v", 1, "-c:v", c, *(["-vf", "format=gbrp16le,lutrgb=r='pow(val/65535\,2.2)*65535':g='pow(val/65535\,2.2)*65535':b='pow(val/65535\,2.2)*65535',format=gbrpf32le"] if c in ("exr", "hdr", "pfm", "phm") else []), *([] if c in ("apng",) else ["-f", "image2", "-update", 1]))
    for e in ("jpg", "jpeg", "jpe", "jfif", "jif"): im.save(D / f"i.{e}", "JPEG", quality=95)
    for e, f in (("png", "PNG"), ("webp", "WEBP"), ("gif", "GIF"), ("bmp", "BMP"), ("dib", "BMP"), ("rle", "BMP"), ("tif", "TIFF"), ("tiff", "TIFF"), ("ico", "ICO"), ("dds", "DDS"), ("icns", "ICNS"), ("avif", "AVIF")):
        try: (im if f not in ("ICNS", "ICO") else im.resize((256, 256))).save(D / f"i.{e}", f)
        except Exception as x: print("could not make", e, x)
    for h in (ROOT / "testdata/formats").glob("o1.heic"): [shutil.copy(h, D / f"i.{e}") for e in ("heic", "heif", "hif")]
    shutil.copy(D / "i.avif", D / "i.avifs") if (D / "i.avif").exists() else None; b = (D / "i.ico").read_bytes(); (D / "i.cur").write_bytes(b[:2] + b"\x02" + b[3:]); v = f'<svg xmlns="http://www.w3.org/2000/svg" width="{W_}" height="{H_}"><rect width="{W_}" height="{H_}" fill="#407850"/></svg>'.encode(); (D / "i.svg").write_bytes(v); (D / "i.svgz").write_bytes(__import__("gzip").compress(v))
    for e in ("psd", "psb"): big = e == "psb"; (D / f"i.{e}").write_bytes(b"8BPS" + struct.pack(">H6xHIIHH", 1, 3, H_, W_, 8, 3) + b"\0" * 12 + struct.pack(">H", 0) + a.transpose(2, 0, 1).tobytes()) if not big else shutil.copy(D / "i.psd", D / "i.psb")
    (D / "i.xpm").write_text('/* XPM */\nstatic char *x[] = {\n"%d %d 2 1",\n"a c #407850",\n"b c #C03020",\n%s\n};\n' % (W_, H_, ",\n".join('"' + ("a" * (W_ // 2) + "b" * (W_ // 2)) + '"' for _ in range(H_))))
    j = __import__("io").BytesIO(); Image.fromarray(np.random.default_rng(1).integers(0, 255, (1200, 1800, 3), np.uint8)).resize((1800, 1200)).save(j, "JPEG", quality=80)
    for e in RAW: (D / f"i.{e}").write_bytes(b"II*\0\x08\0\0\0\0\0\0\0\0\0\0\0" + b"\x07" * 900 + j.getvalue() + b"\x05" * 900)
    # ---- films: container by its name, then by force
    V, S_ = ["-f", "lavfi", "-i", f"testsrc2=s={W_}x{H_}:r=25:d=2"], ["-f", "lavfi", "-i", "sine=d=2:r=48000"]; P = ["-pix_fmt", "yuv420p"]
    x264, aac = ["-c:v", "libx264", *P], ["-c:a", "aac"]; mp2v = ["-c:v", "mpeg2video", *P, "-c:a", "mp2"]; raw = lambda c, f: [*V, "-c:v", c, *P, "-f", f]
    R = {"mp4 m4v f4v mp4v ismv lrv mqv": [*V, *S_, *x264, *aac, "-f", "mp4"], "mov qt": [*V, *S_, *x264, *aac, "-f", "mov"], "3gp 3gpp 3gp2 3g2": [*V, *S_, *x264, *aac, "-f", "3gp"], "mkv mk3d": [*V, *S_, *x264, *aac, "-f", "matroska"], "webm": [*V, *S_, "-c:v", "libvpx-vp9", "-c:a", "libopus"], "avi divx xvid": [*V, *S_, "-c:v", "mpeg4", *P, "-c:a", "libmp3lame", "-f", "avi"], "wmv asf wm dvr-ms": [*V, *S_, "-c:v", "wmv2", *P, "-c:a", "wmav2", "-f", "asf"], "mpg mpeg mpe vob evo m2p tod vro pva": [*V, *S_, *mp2v, "-f", "vob"], "ts m2ts mts m2t tp trp": [*V, *S_, *x264, *aac, "-f", "mpegts"], "flv": [*V, "-f", "lavfi", "-i", "sine=d=2:r=44100", *x264, *aac, "-f", "flv"], "ogv ogm ogx": [*V, *S_, "-c:v", "libtheora", *P, "-c:a", "libvorbis", "-f", "ogg"], "264 h264 avc": raw("libx264", "h264"), "265 h265 hevc": raw("libx265", "hevc"), "m1v mpv": raw("mpeg1video", "mpeg1video"), "m2v mp2v mpv2": raw("mpeg2video", "mpeg2video"), "mjpeg mjpg mjp": [*V, "-c:v", "mjpeg", "-pix_fmt", "yuvj420p", "-f", "mjpeg"], "ivf": raw("libvpx", "ivf"), "obu av1": raw("libsvtav1", "obu"), "mxf": [*V, *S_, "-c:v", "mpeg2video", *P, "-c:a", "pcm_s16le", "-f", "mxf"], "gxf": ["-f", "lavfi", "-i", "testsrc2=s=720x576:r=25:d=2", *S_, "-c:v", "mpeg2video", *P, "-c:a", "pcm_s16le", "-f", "gxf"], "nut": [*V, *S_, *x264, *aac, "-f", "nut"], "y4m": raw("wrapped_avframe", "yuv4mpegpipe"), "rm rmvb rv ivr": [*V, "-c:v", "rv20", *P, "-f", "rm"], "swf": [*V, "-c:v", "flv", *P, "-f", "swf"], "dv dif": ["-f", "lavfi", "-i", "testsrc2=s=720x576:r=25:d=2", "-f", "lavfi", "-i", "sine=d=2:r=48000", "-target", "pal-dv"], "roq": ["-f", "lavfi", "-i", "testsrc2=s=320x192:r=30:d=2", "-c:v", "roqvideo", "-f", "roq"], "amv": ["-f", "lavfi", "-i", "testsrc2=s=160x112:r=25:d=2", "-f", "lavfi", "-i", "sine=d=2:r=22050", "-c:v", "amv", "-c:a", "adpcm_ima_amv", "-block_size", 882, "-ac", 1, "-f", "amv"], "wtv": [*V, *S_, *mp2v, "-f", "wtv"], "h263": ["-f", "lavfi", "-i", "testsrc2=s=352x288:r=25:d=2", "-c:v", "h263", "-f", "h263"], "h261": ["-f", "lavfi", "-i", "testsrc2=s=352x288:r=25:d=2", "-c:v", "h261", "-f", "h261"], "mj2": [*V, "-c:v", "jpeg2000", *P, "-f", "mp4"], "vc1": [], "mks": []}
    for es, c in R.items():
        for e in es.split(): c and e in VIDEO and ff(f"v.{e}", *c)
    A = {"mp3 mpa": ["libmp3lame", "mp3"], "flac": ["flac", "flac"], "wav rf64": ["pcm_s16le", "wav"], "w64": ["pcm_s16le", "w64"], "m4a m4b m4r": ["aac", "ipod"], "aac adts": ["aac", "adts"], "ogg oga": ["libvorbis", "ogg"], "opus": ["libopus", "ogg"], "spx": ["libspeex", "ogg"], "wma": ["wmav2", "asf"], "xwma": ["wmav2", "asf"], "aiff aif aifc": ["pcm_s16be", "aiff"], "mka weba": ["libopus", "matroska"], "ac3": ["ac3", "ac3"], "eac3 ec3": ["eac3", "eac3"], "dts": ["dca", "dts"], "thd truehd": ["truehd", "truehd"], "mlp": ["mlp", "mlp"], "au snd": ["pcm_s16be", "au"], "caf": ["pcm_s16be", "caf"], "voc": ["pcm_u8", "voc"], "sox": ["pcm_s32le", "sox"], "wv": ["wavpack", "wv"], "tta": ["tta", "tta"], "mp2 mp1": ["mp2", "mp2"], "amr": ["libopencore_amrnb", "amr"], "g722": ["g722", "g722"], "ra": ["real_144", "rm"], "latm loas": ["aac", "latm"], "adx": ["adpcm_adx", "adx"], "ast": ["pcm_s16be_planar", "ast"], "oma aa3 omg": ["libmp3lame", "oma"], "sbc": ["sbc", "sbc"], "dfpwm": ["dfpwm", "dfpwm"], "sln": ["pcm_s16le", "s16le"], "rso": ["pcm_u8", "rso"], "gsm": ["libgsm", "gsm"]}
    rate = {"amr": 8000, "ra": 8000, "gsm": 8000, "sln": 8000, "rso": 8000, "g722": 16000, "spx": 16000, "sbc": 44100, "oma": 44100, "aa3": 44100, "omg": 44100}; two = {"dts", "sbc", "oma", "aa3", "omg", "adx"}
    for es, (c, f) in A.items():
        for e in es.split(): ff(f"a.{e}", "-f", "lavfi", "-i", "sine=d=2:r=48000", "-strict", -2, "-c:a", c, "-ar", rate.get(e, 48000), "-ac", 2 if e in two else 1, "-f", f)
    # a small tracker song: one sample, one pattern
    smp = bytes((int(60 * np.sin(i / 32 * 2 * np.pi)) & 255) for i in range(64)); n = b"sine".ljust(22, b"\0") + struct.pack(">HBBHH", 32, 0, 64, 0, 32); e0 = b"\0" * 22 + struct.pack(">HBBHH", 0, 0, 0, 0, 1); pat = bytearray(1024); [pat.__setitem__(slice(r * 16, r * 16 + 4), bytes([1, 0xAC, 0x10, 0])) for r in range(0, 64, 8)]; (D / "a.mod").write_bytes(b"song".ljust(20, b"\0") + n + e0 * 30 + bytes([1, 127]) + bytes(128) + b"M.K." + bytes(pat) + smp)
def run():
    with Hidden() as h:
        a = h.app(inst="-types", env={"CLEARPANE_DATA": str(D / "data")}); a.ask("mods none"); a.resize(900, 640); ref = np.asarray(Image.open(D / "src.png")).astype(int)
        for p in sorted(D.glob("[iva].*")):
            a.open(p); t = time.time(); s = {}
            while time.time() - t < 10:
                s = a.stats()
                if s["shown"] == p.name and (s["err"] or s["idle"] or s["anim"] or time.time() - t > 2): break
                time.sleep(.01)
            good = s["shown"] == p.name and not s["err"]; e = p.suffix[1:]
            if p.stem != "i": m = json.loads(a.ask("media")) or {}; good = good and bool(m.get("ready")) and (p.stem == "a" or m["size"][0] > 0) and "damaged" not in (s["toast"] or "")
            ok(f".{e} opens", good, (s["shown"], s["err"], s["toast"]))
            # pictures that keep all colours have to look the same
            if good and p.stem == "i" and e not in RAW + ["pgm", "pbm", "xbm", "wbmp", "xpm", "svg", "svgz", "ico", "cur", "icns", "heic", "heif", "hif", "gif", "fits", "fit", "fts"]:
                time.sleep(.05); g = a.grab().astype(int); z, o = a.stats()["zoom"], a.stats()["off"]; q = [(int(o[0] + (x + .5) * z), int(o[1] + (y + .5) * z), ref[y, x]) for x, y in ((30, 100), (160, 90), (280, 120))]; d = max(np.abs(g[y, x] - c).max() for x, y, c in q); ok(f".{e} has the right colours", d <= (14 if e in ("dds", "jpg", "hdr", "rgbe", "exr", "pfm", "phm", "avif", "avifs") else 7), [(g[y, x].tolist(), c.tolist()) for x, y, c in q])
        a.ask("quit"); a.close()
if __name__ == "__main__":
    make(); run(); have = {p.suffix[1:] for p in D.glob("[iva].*")}; print("not tested, no sample could be made:", " ".join(e for e in IMAGE + VIDEO + AUDIO if e not in have)); print(f"{len(IMAGE)} picture, {len(VIDEO)} film and {len(AUDIO)} sound endings, {len(have)} of {len(set(IMAGE + VIDEO + AUDIO))} tested"); print(f"{sum(results)} of {len(results)} passed"); shutil.rmtree(D, ignore_errors=True); sys.exit(sum(results) != len(results))
