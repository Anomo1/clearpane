"""Builds dist/ClearpaneSetup.exe: the programs, the player and the licences, packed behind the setup program."""
import ctypes as C, json, shutil, struct, subprocess, sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
REL, DIST, M = ROOT / "target" / "release", ROOT / "dist", (1 << 64) - 1


def licences():
    meta = json.loads(subprocess.run(["cargo", "metadata", "--format-version", "1", "--filter-platform", "x86_64-pc-windows-msvc"], cwd=ROOT, capture_output=True, check=True).stdout)
    used = {n["id"] for n in meta["resolve"]["nodes"]}
    out = ["Clearpane uses the work of many people. Thank you. Their licences follow.", "",
           "The player (libmpv-2.dll) and the film writer (ffmpeg.exe) are separate files under the GNU Lesser General Public License 2.1 or later and 3 or later. You may replace them with your own builds. Their source code: https://github.com/mpv-player/mpv and https://github.com/FFmpeg/FFmpeg, built by https://github.com/zhongfly/mpv-winbuild.",
           "It contains mpv, FFmpeg, libass, libplacebo, dav1d and others. Build and links to all sources: https://github.com/zhongfly/mpv-winbuild", ""]
    same = {}
    for p in sorted(meta["packages"], key=lambda p: p["name"]):
        if p["id"] not in used or not p["source"]: continue
        d = Path(p["manifest_path"]).parent
        fs = sorted(f for f in d.iterdir() if f.is_file() and f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE")))
        t = "\n\n".join(f.read_text("utf8", "replace").strip() for f in fs) or f"Licence: {p['license']}"
        same.setdefault(t, []).append(f"{p['name']} {p['version']} ({p['license']})")
    for t, names in same.items(): out += ["=" * 80, *names, "", t, ""]
    for n, f in (("libjpeg-turbo", ROOT / "third_party/libjpeg-turbo/LICENSE.md"), ("libmpv: GNU LGPL 2.1 or later", ROOT / "third_party/licences/LGPL-2.1.txt"), ("FFmpeg (ffmpeg.exe and inside libmpv): GNU LGPL 3 or later, built by github.com/zhongfly/mpv-winbuild, source at ffmpeg.org", ROOT / "third_party/licences/LGPL-3.0.txt"), ("GNU GPL 3, which the LGPL 3 refers to", ROOT / "third_party/licences/GPL-3.0.txt")): out += ["=" * 80, n, "", f.read_text("utf8", "replace").strip(), ""]
    (REL / "licences.txt").write_text("\n".join(out), "utf8", newline="\r\n")
    return sum(map(len, same.values()))


def pack(d):
    cab = C.WinDLL("cabinet", use_last_error=True); h = C.c_void_p(); n = C.c_size_t()
    assert cab.CreateCompressor(5, None, C.byref(h)), C.get_last_error()
    b = C.create_string_buffer(len(d) + 65536)
    assert cab.Compress(h, d, C.c_size_t(len(d)), b, C.c_size_t(len(b)), C.byref(n)), C.get_last_error()
    cab.CloseCompressor(h); return b.raw[:n.value]


def check(d):
    h, d = 0xcbf29ce484222325, d + bytes(-len(d) % 8)
    for (v,) in struct.iter_unpack("<Q", d): h = ((h ^ v) * 0x100000001b3) & M; h = ((h << 5) | (h >> 59)) & M
    return h


def private(d):
    """The compiler writes the folder of this user into the program. The name goes out, the length stays."""
    n = Path.home().name
    for c in ("utf8", "utf-16le"): d = d.replace(n.encode(c), ("x" * len(n)).encode(c))
    return d


def main():
    if "--nobuild" not in sys.argv: subprocess.run(["cargo", "build", "--release"], cwd=ROOT, check=True)
    n = licences(); DIST.mkdir(exist_ok=True)
    shutil.copy(ROOT / "third_party/mpv/libmpv-2.dll", REL / "libmpv-2.dll"); shutil.copy(ROOT / "third_party/ffmpeg/ffmpeg.exe", REL / "ffmpeg.exe")
    head, body = b"", b""; names = ["clearpane.exe", "clearpane-open.exe", "libmpv-2.dll", "ffmpeg.exe", "licences.txt"]
    ds = [private((REL / f).read_bytes()) if f.startswith("clearpane") else (REL / f).read_bytes() for f in names]
    # Windows does the packing outside of Python's lock, so the files go at the same time.
    with ThreadPoolExecutor() as ex: zs = list(ex.map(pack, ds))
    for f, d, z in zip(names, ds, zs):
        e = f.encode()
        head += struct.pack("<Q", len(e)) + e + struct.pack("<QQQ", len(d), check(d), len(z)); body += z
    blob = struct.pack("<Q", len(names)) + head + body
    out = DIST / "ClearpaneSetup.exe"; out.write_bytes(private((REL / "clearpane-setup.exe").read_bytes()) + blob + struct.pack("<Q", len(blob)) + b"CLRPANE1")
    print(f"{out.name}: {out.stat().st_size / 1e6:.1f} MB, licences of {n} packages")


if __name__ == "__main__": main()
