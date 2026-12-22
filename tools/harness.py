"""Runs programs on an invisible Windows desktop, sends input to their window only and photographs them.

Never touches the real mouse, keyboard or focus. Use from tests:  with Hidden() as h: app = h.app(); app.ask("open 0 C:/x.jpg")
"""
import ctypes as C, ctypes.wintypes as W, json, os, struct, subprocess, sys, time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
EXE = ROOT / "target" / "release" / "clearpane.exe"
u, k, g, a = (C.WinDLL(n, use_last_error=True) for n in ("user32", "kernel32", "gdi32", "advapi32"))
u.SetProcessDpiAwarenessContext(C.c_void_p(-4))
for f, r, p in [
    (u.CreateDesktopW, W.HANDLE, [W.LPCWSTR, C.c_void_p, C.c_void_p, W.DWORD, W.DWORD, C.c_void_p]),
    (u.SetThreadDesktop, W.BOOL, [W.HANDLE]), (u.CloseDesktop, W.BOOL, [W.HANDLE]),
    (u.GetThreadDesktop, W.HANDLE, [W.DWORD]),
    (u.PostMessageW, W.BOOL, [W.HWND, W.UINT, C.c_size_t, C.c_ssize_t]),
    (u.PrintWindow, W.BOOL, [W.HWND, W.HDC, W.UINT]), (u.GetWindowDC, W.HDC, [W.HWND]), (u.GetDC, W.HDC, [W.HWND]), (u.ReleaseDC, C.c_int, [W.HWND, W.HDC]),
    (g.CreateCompatibleDC, W.HDC, [W.HDC]), (g.CreateCompatibleBitmap, W.HBITMAP, [W.HDC, C.c_int, C.c_int]), (g.SelectObject, W.HANDLE, [W.HDC, W.HANDLE]),
    (g.DeleteObject, W.BOOL, [W.HANDLE]), (g.DeleteDC, W.BOOL, [W.HDC]), (g.GetDIBits, C.c_int, [W.HDC, W.HBITMAP, W.UINT, W.UINT, C.c_void_p, C.c_void_p, W.UINT]),
    (u.GetWindowRect, W.BOOL, [W.HWND, C.c_void_p]), (u.GetClientRect, W.BOOL, [W.HWND, C.c_void_p]), (u.ClientToScreen, W.BOOL, [W.HWND, C.c_void_p]),
    (u.SetWindowPos, W.BOOL, [W.HWND, W.HWND, C.c_int, C.c_int, C.c_int, C.c_int, W.UINT]),
    (u.GetWindowThreadProcessId, W.DWORD, [W.HWND, C.c_void_p]), (u.IsWindowVisible, W.BOOL, [W.HWND]),
    (k.OpenProcess, W.HANDLE, [W.DWORD, W.BOOL, W.DWORD]), (k.TerminateProcess, W.BOOL, [W.HANDLE, W.UINT]),
    (k.WaitForSingleObject, W.DWORD, [W.HANDLE, W.DWORD]), (k.CloseHandle, W.BOOL, [W.HANDLE]),
]:
    f.restype, f.argtypes = r, p
ENUM = C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
u.EnumDesktopWindows.argtypes = [W.HANDLE, ENUM, W.LPARAM]


class SI(C.Structure):
    _fields_ = [("cb", W.DWORD), ("r", W.LPWSTR), ("desktop", W.LPWSTR), ("title", W.LPWSTR)] + [(n, W.DWORD) for n in "x y cx cy ccx ccy fill flags".split()] + [("show", W.WORD), ("cbr", W.WORD), ("r2", C.c_void_p), ("i", W.HANDLE), ("o", W.HANDLE), ("e", W.HANDLE)]


class PI(C.Structure):
    _fields_ = [("hp", W.HANDLE), ("ht", W.HANDLE), ("pid", W.DWORD), ("tid", W.DWORD)]


k.CreateProcessW.argtypes = [W.LPCWSTR, W.LPWSTR, C.c_void_p, C.c_void_p, W.BOOL, W.DWORD, C.c_void_p, W.LPCWSTR, C.c_void_p, C.c_void_p]


def qpc():
    v = C.c_longlong(); k.QueryPerformanceCounter(C.byref(v)); return v.value


def sid():
    out = subprocess.run(["whoami", "/user", "/fo", "csv", "/nh"], capture_output=True, text=True).stdout
    return out.strip().split('","')[-1].strip('"')


class Window:
    def __init__(self, hwnd): self.h = hwnd

    def size(self):
        r = W.RECT(); u.GetClientRect(self.h, C.byref(r)); return r.right, r.bottom

    def grab(self, flag=3):
        """Client area as a numpy array (h, w, 3) RGB. Flag 3 = client only + full content."""
        import numpy as np
        w, h = self.size()
        if w < 1 or h < 1: return None
        dc = u.GetDC(self.h); m = g.CreateCompatibleDC(dc); b = g.CreateCompatibleBitmap(dc, w, h); o = g.SelectObject(m, b)
        u.PrintWindow(self.h, m, flag)
        g.SelectObject(m, o)
        bi = struct.pack("IiiHHIIiiII", 40, w, -h, 1, 32, 0, 0, 0, 0, 0, 0)
        buf = (C.c_ubyte * (w * h * 4))()
        g.GetDIBits(m, b, 0, h, buf, C.create_string_buffer(bi, 44), 0)
        g.DeleteObject(b); g.DeleteDC(m); u.ReleaseDC(self.h, dc)
        return np.frombuffer(buf, np.uint8).reshape(h, w, 4)[:, :, 2::-1].copy()

    def save(self, path, **kw):
        from PIL import Image
        a = self.grab(**kw); Image.fromarray(a).save(path); return a

    def post(self, m, w=0, l=0): u.PostMessageW(self.h, m, w, l)

    def _l(self, x, y): return (int(y) & 0xffff) << 16 | (int(x) & 0xffff)

    def _screen(self, x, y):
        p = W.POINT(int(x), int(y)); u.ClientToScreen(self.h, C.byref(p)); return self._l(p.x, p.y)

    def wheel(self, delta, x, y, keys=0, horizontal=False): self.post(0x20E if horizontal else 0x20A, (delta & 0xffff) << 16 | keys, self._screen(x, y))
    def move(self, x, y, down=False): self.post(0x200, 1 if down else 0, self._l(x, y))
    def down(self, x, y, keys=1): self.post(0x201, keys, self._l(x, y))
    def up(self, x, y): self.post(0x202, 0, self._l(x, y))
    def click(self, x, y): self.move(x, y); self.down(x, y); self.up(x, y)
    def dbl(self, x, y): self.click(x, y); self.post(0x203, 1, self._l(x, y)); self.up(x, y)
    def rclick(self, x, y): self.move(x, y); self.post(0x204, 2, self._l(x, y)); self.post(0x205, 0, self._l(x, y))
    def key(self, vk): self.post(0x100, vk, 1); self.post(0x101, vk, 0xC0000001)
    def char(self, s):
        b = s.encode("utf-16-le")
        for i in range(0, len(b), 2): self.post(0x102, b[i] | b[i + 1] << 8, 1)
    def resize(self, w, h): u.SetWindowPos(self.h, None, 0, 0, w, h, 0x0002 | 0x0004 | 0x0010)


class App(Window):
    """Our own app, reached through its pipe."""
    def __init__(self, hidden, inst, args=(), env=None):
        self.inst, self.hidden = inst, hidden
        self.t0 = qpc()
        self.proc = hidden.run(EXE, *args, env={"CLEARPANE_INSTANCE": inst, "CLEARPANE_TEST": "1", "CLEARPANE_LANG": "en", "CLEARPANE_DATA": str(ROOT / "out" / ("data" + inst)), **(env or {})})
        self.pipe = None
        path = rf"\\.\pipe\clearpane-{sid()}{inst}"
        for _ in range(2000):
            try: self.pipe = open(path, "r+b", buffering=0); break
            except OSError: time.sleep(0.005)
        assert self.pipe, "app did not start"
        self.h = int(self.ask("hwnd"))

    def ask(self, line):
        self.pipe.write(line.encode() + b"\n")
        out = b""
        while not out.endswith(b"\n"):
            b = self.pipe.read(65536)
            if not b: raise EOFError("app is gone")
            out += b
        return out.decode("utf8", "replace").rstrip("\n")

    def grab(self, flag=3):
        """Exactly the frame the app draws now. (PrintWindow can be one frame behind on an invisible desktop.)"""
        import numpy as np
        f = ROOT / "out" / f"grab{self.inst}.raw"; w, h = map(int, self.ask(f"grab {f}").split())
        return np.fromfile(f, np.uint8).reshape(h, w, 4)[:, :, 2::-1].copy()

    def stats(self): return json.loads(self.ask("stats"))
    def open(self, path): return self.ask(f"open {qpc()} {path}")

    def wait(self, cond, timeout=30, step=0.02):
        t = time.time()
        while time.time() - t < timeout:
            s = self.stats()
            if cond(s): return s
            time.sleep(step)
        raise TimeoutError(json.dumps(s))

    def close(self):
        try: self.ask("quit")
        except (OSError, EOFError): pass
        k.WaitForSingleObject(self.proc.hp, 5000)
        k.TerminateProcess(self.proc.hp, 1)


class Hidden:
    def __init__(self, name="ClearpaneTest"): self.name, self.procs = name + str(os.getpid()), []

    def __enter__(self):
        self.old = u.GetThreadDesktop(k.GetCurrentThreadId())
        self.d = u.CreateDesktopW(self.name, None, None, 0, 0x10000000, None)
        assert self.d, C.get_last_error()
        assert u.SetThreadDesktop(self.d), C.get_last_error()
        return self

    def __exit__(self, *_):
        for p in self.procs: k.TerminateProcess(p.hp, 1); k.CloseHandle(p.hp); k.CloseHandle(p.ht)
        u.SetThreadDesktop(self.old); u.CloseDesktop(self.d)

    def run(self, exe, *args, env=None):
        si = SI(); si.cb = C.sizeof(SI); si.desktop = "WinSta0\\" + self.name; si.flags = 1; si.show = 4
        pi = PI()
        cmd = C.create_unicode_buffer(subprocess.list2cmdline([str(exe), *map(str, args)]))
        e = {**os.environ, **(env or {})}
        block = C.create_unicode_buffer("".join(f"{a}={b}\0" for a, b in e.items()) + "\0")
        if not k.CreateProcessW(None, cmd, None, None, False, 0x400 | 0x08000000, block, str(Path(exe).parent), C.byref(si), C.byref(pi)): raise C.WinError(C.get_last_error())
        self.procs.append(pi)
        return pi

    def app(self, *args, inst="-test", env=None): return App(self, inst, args, env)

    def windows(self, pid=None, visible=True):
        out = []
        def cb(h, _):
            p = W.DWORD(); u.GetWindowThreadProcessId(h, C.byref(p))
            if (pid is None or p.value == pid) and (not visible or u.IsWindowVisible(h)): out.append(Window(h))
            return True
        u.EnumDesktopWindows(self.d, ENUM(cb), 0)
        return out
