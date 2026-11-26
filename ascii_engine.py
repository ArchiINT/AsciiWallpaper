"""
ascii_engine.py — маленький движок для ASCII-«картин» в терминале.

* Canvas: символ + цвет символа (fg) + цвет фона (bg) на каждую клетку, всё — numpy.
* encode(): собирает ANSI-кадр векторно. Escape-коды цвета пишутся только
  там, где цвет реально поменялся относительно соседа слева, так что
  байт на кадр гораздо меньше, чем «в лоб».
* Мышь: SGR-режим (1006) + отслеживание любого движения (1003) —
  курсор виден сцене даже без нажатий.
* run(): цикл с ограничением FPS, ресайзом, паузой и подсказкой.
"""
import math
import os
import re
import select
import shutil
import sys
import termios
import time
import tty

import numpy as np


# ─────────────────────────────── символы ──────────────────────────────────
class Charset:
    """Символ ↔ индекс. В canvas хранится индекс, в кадр идёт UTF-8."""

    def __init__(self):
        self.chars = [" "]
        self.index = {" ": 0}
        self._table = None

    def __call__(self, c):
        i = self.index.get(c)
        if i is None:
            i = len(self.chars)
            self.chars.append(c)
            self.index[c] = i
            self._table = None
        return i

    def many(self, s):
        return np.array([self(c) for c in s], dtype=np.int32)

    def table(self):
        if self._table is None:
            t = np.zeros((len(self.chars), 3), np.uint8)
            for i, c in enumerate(self.chars):
                b = c.encode("utf-8")[:3]
                t[i, : len(b)] = list(b)
            self._table = t
        return self._table


CH = Charset()


class Canvas:
    def __init__(self, W, H):
        self.W, self.H = W, H
        self.ch = np.zeros((H, W), np.int32)
        self.fg = np.zeros((H, W, 3), np.float32)
        self.bg = np.zeros((H, W, 3), np.float32)

    def text(self, x, y, s, fg=(1, 1, 1), bg=None):
        if not (0 <= y < self.H):
            return
        for i, c in enumerate(s):
            xx = x + i
            if 0 <= xx < self.W:
                self.ch[y, xx] = CH(c)
                self.fg[y, xx] = fg
                if bg is not None:
                    self.bg[y, xx] = bg


# ─────────────────────────────── энкодер ──────────────────────────────────
_DIG = np.array([list(f"{i:03d}".encode()) for i in range(256)], dtype=np.uint8)
_BGP = np.frombuffer(b"\x1b[48;2;", np.uint8)
_FGP = np.frombuffer(b"\x1b[38;2;", np.uint8)
_S = 41  # байт на клетку: 19 (фон) + 19 (цвет символа) + 3 (UTF-8 символ)


def encode(cv):
    ch, fg, bg = cv.ch, cv.fg, cv.bg
    H, W = ch.shape
    # 64 уровня на канал: глазу незаметно, а одинаковых соседей больше
    fg8 = (np.clip(fg, 0, 1) * 255).astype(np.uint8) & 0xFC
    bg8 = (np.clip(bg, 0, 1) * 255).astype(np.uint8) & 0xFC
    space = ch == 0

    bg_emit = np.ones((H, W), bool)
    bg_emit[:, 1:] = np.any(bg8[:, 1:] != bg8[:, :-1], axis=-1)

    # цвет символа меняем, только если он отличается от последнего
    # непустого символа в этой строке
    cols = np.where(~space, np.arange(W, dtype=np.int32)[None, :], -1)
    last = np.maximum.accumulate(cols, axis=1)
    prev = np.full_like(last, -1)
    prev[:, 1:] = last[:, :-1]
    prev_fg = np.take_along_axis(fg8, np.maximum(prev, 0)[..., None], axis=1)
    same = (prev >= 0) & np.all(prev_fg == fg8, axis=-1)
    fg_emit = ~space & ~same

    buf = np.zeros((H, W * _S + 2), np.uint8)
    cell = buf[:, : W * _S].reshape(H, W, _S)
    cell[..., 0:7] = _BGP
    cell[..., 7:10] = _DIG[bg8[..., 0]]
    cell[..., 10] = 59
    cell[..., 11:14] = _DIG[bg8[..., 1]]
    cell[..., 14] = 59
    cell[..., 15:18] = _DIG[bg8[..., 2]]
    cell[..., 18] = 109
    cell[..., 19:26] = _FGP
    cell[..., 26:29] = _DIG[fg8[..., 0]]
    cell[..., 29] = 59
    cell[..., 30:33] = _DIG[fg8[..., 1]]
    cell[..., 33] = 59
    cell[..., 34:37] = _DIG[fg8[..., 2]]
    cell[..., 37] = 109
    cell[..., 38:41] = CH.table()[ch]
    cell[..., 0:19] *= bg_emit[..., None]
    cell[..., 19:38] *= fg_emit[..., None]
    buf[:, -2] = 13
    buf[:, -1] = 10
    buf[-1, -2:] = 0  # последняя строка без переноса — иначе экран прокрутится
    flat = buf.ravel()
    return flat[flat != 0].tobytes()


# ─────────────────────────────── утилиты ──────────────────────────────────
def mix(a, b, k):
    k = np.asarray(k, dtype=np.float32)
    if k.ndim >= 2:
        k = k[..., None]
    return a + (np.asarray(b, np.float32) - a) * k


def smoothstep(e0, e1, x):
    x = np.clip((x - e0) / (e1 - e0), 0.0, 1.0)
    return x * x * (3 - 2 * x)


def box_blur(a, rx, ry):
    """Быстрый box-blur (H,W,3) через кумулятивные суммы."""
    if rx > 0:
        c = np.cumsum(np.pad(a, ((0, 0), (rx + 1, rx), (0, 0))), axis=1)
        a = (c[:, 2 * rx + 1:] - c[:, : -2 * rx - 1]) / (2 * rx + 1)
    if ry > 0:
        c = np.cumsum(np.pad(a, ((ry + 1, ry), (0, 0), (0, 0))), axis=0)
        a = (c[2 * ry + 1:] - c[: -2 * ry - 1]) / (2 * ry + 1)
    return a


def bloom(E, rx=4, ry=2):
    """Свечение: два прохода box-blur ≈ гаусс."""
    b = box_blur(E, rx, ry)
    return box_blur(b, rx, ry)


def value_noise(x, y, seed=0.0):
    ix, iy = np.floor(x), np.floor(y)
    fx, fy = x - ix, y - iy
    ux, uy = fx * fx * (3 - 2 * fx), fy * fy * (3 - 2 * fy)

    def h(i, j):
        v = np.sin(i * 127.1 + j * 311.7 + seed * 74.7) * 43758.5453
        return v - np.floor(v)

    a, b = h(ix, iy), h(ix + 1, iy)
    c, d = h(ix, iy + 1), h(ix + 1, iy + 1)
    return a + (b - a) * ux + (c - a) * uy + (a - b - c + d) * ux * uy


def fbm(x, y, octaves=4, seed=0.0):
    f, amp = 0.0, 0.5
    for _ in range(octaves):
        f = f + amp * value_noise(x, y, seed)
        x, y = 1.7 * x + 1.1 * y + 3.1, -1.1 * x + 1.7 * y + 1.7
        amp *= 0.5
    return f / (1 - 0.5 ** octaves)


def hsv(h, s, v):
    h = (h % 1.0) * 6
    i = int(h)
    f = h - i
    p, q, t = v * (1 - s), v * (1 - s * f), v * (1 - s * (1 - f))
    return [(v, t, p), (q, v, p), (p, v, t), (p, q, v), (t, p, v), (v, p, q)][i % 6]


# ─────────────────────────────── ввод ─────────────────────────────────────
_MOUSE = re.compile(rb"\x1b\[<(\d+);(\d+);(\d+)([Mm])")


class Input:
    def __init__(self):
        self.mx = None  # колонка курсора (None — мышь ещё не двигалась)
        self.my = None  # строка курсора
        self.buttons = set()
        self.clicks = []  # [(x, y, кнопка)] за этот кадр
        self.wheel = 0
        self.keys = []

    def poll(self, fd):
        self.clicks = []
        self.wheel = 0
        self.keys = []
        data = b""
        while select.select([fd], [], [], 0)[0]:
            chunk = os.read(fd, 4096)
            if not chunk:
                break
            data += chunk
        if not data:
            return
        rest = bytearray()
        pos = 0
        for m in _MOUSE.finditer(data):
            rest += data[pos:m.start()]
            pos = m.end()
            b, x, y, kind = int(m[1]), int(m[2]) - 1, int(m[3]) - 1, m[4]
            self.mx, self.my = x, y
            if b & 64:
                self.wheel += 1 if (b & 1) == 0 else -1
            elif kind == b"M":
                if not (b & 32):
                    self.buttons.add(b & 3)
                    self.clicks.append((x, y, b & 3))
            else:
                self.buttons.discard(b & 3)
        rest += data[pos:]
        i = 0
        while i < len(rest):
            if rest[i] == 0x1B and rest[i + 1: i + 2] == b"[" and i + 2 < len(rest):
                self.keys.append({65: "up", 66: "down", 67: "right", 68: "left"}.get(rest[i + 2], "?"))
                i += 3
            elif rest[i] == 0x1B:
                self.keys.append("esc")
                i += 1
            else:
                self.keys.append(chr(rest[i]))
                i += 1


# ─────────────────────────────── цикл ─────────────────────────────────────
def run(make_scene, title, help_text, fps=60):
    """make_scene(W, H) → объект с методом frame(t, dt, inp) → Canvas."""
    import argparse

    ap = argparse.ArgumentParser(description=title)
    ap.add_argument("--fps", type=float, default=fps)
    args = ap.parse_args()

    out = sys.stdout.buffer
    fd = sys.stdin.fileno()
    old = termios.tcgetattr(fd)
    tty.setcbreak(fd)
    out.write(b"\x1b[?1049h\x1b[?25l\x1b[2J\x1b[?1003h\x1b[?1006h")
    out.flush()

    inp = Input()
    scene = None
    size = None
    t = 0.0
    paused = False
    show_help = True
    help_until = 7.0
    fps_avg = 0.0
    last = time.perf_counter()
    start = last
    try:
        while True:
            inp.poll(fd)
            if "q" in inp.keys or "esc" in inp.keys:
                break
            if " " in inp.keys:
                paused = not paused
            if "h" in inp.keys:
                show_help = not show_help
                help_until = 1e9

            cols, lines = shutil.get_terminal_size((80, 24))
            if (cols, lines) != size:
                size = (cols, lines)
                scene = make_scene(cols, lines)
                out.write(b"\x1b[0m\x1b[2J")

            now = time.perf_counter()
            dt = min(now - last, 0.1)
            last = now
            fps_avg = fps_avg * 0.93 + (1.0 / max(dt, 1e-6)) * 0.07
            if not paused:
                t += dt
            cv = scene.frame(t, 0.0 if paused else dt, inp)

            if show_help and (now - start) < help_until:
                lines_ = [title, *help_text, f"{fps_avg:.0f} fps   h — скрыть/показать"]
                w = max(len(s) for s in lines_) + 4
                for i, s in enumerate(lines_):
                    cv.text(2, 1 + i, ("  " + s).ljust(w), fg=(0.85, 0.85, 0.95), bg=(0.03, 0.03, 0.06))
            elif paused:
                cv.text(2, 1, "  ПАУЗА  ", fg=(1, 1, 1), bg=(0.2, 0.0, 0.1))

            out.write(b"\x1b[H" + encode(cv))
            out.flush()

            wait = 1.0 / args.fps - (time.perf_counter() - now)
            if wait > 0:
                time.sleep(wait)
    except KeyboardInterrupt:
        pass
    finally:
        out.write(b"\x1b[?1003l\x1b[?1006l\x1b[0m\x1b[?25h\x1b[?1049l")
        out.flush()
        termios.tcsetattr(fd, termios.TCSADRAIN, old)
