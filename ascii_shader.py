#!/usr/bin/env python3
"""
ascii_shader.py — цветные ASCII-анимации математических функций в терминале.

Управление:
  ← / → или n / p   — предыдущая / следующая сцена
  1..8              — перейти к сцене
  space             — пауза
  a                 — автосмена сцен (вкл/выкл)
  + / -             — скорость времени
  q / Esc           — выход

Нужен терминал с truecolor (alacritty, kitty, wezterm, gnome-terminal...).
Быстрота: каждый кадр целиком считается numpy-векторами, а ANSI-строка
собирается не циклом Python, а прямо в байтовом массиве numpy.
"""
import math
import os
import select
import shutil
import sys
import termios
import time
import tty

import numpy as np

TAU = 2 * math.pi

# ───────────────────────── быстрый ANSI-энкодер ──────────────────────────
RAMP = np.frombuffer(b" .,-~:;=!*#$@", dtype=np.uint8)
DIG = np.array([list(f"{i:03d}".encode()) for i in range(256)], dtype=np.uint8)
PREFIX = np.frombuffer(b"\x1b[38;2;", dtype=np.uint8)


def encode(I, C):
    """I: HxW яркость 0..1 (→ символ), C: HxWx3 цвет 0..1 → байты кадра.
    Каждая клетка = ровно 20 байт: ESC[38;2;RRR;GGG;BBBm + символ."""
    H, W = I.shape
    I = np.nan_to_num(I, nan=0.0)
    C = np.nan_to_num(C, nan=0.0)
    n = len(RAMP) - 1
    idx = np.clip(I * n + 0.5, 0, n).astype(np.intp)
    c8 = (np.clip(C, 0.0, 1.0) * 255.0).astype(np.uint8)
    buf = np.empty((H, W * 20 + 2), dtype=np.uint8)
    cell = buf[:, : W * 20].reshape(H, W, 20)
    cell[..., 0:7] = PREFIX
    cell[..., 7:10] = DIG[c8[..., 0]]
    cell[..., 10] = 59  # ';'
    cell[..., 11:14] = DIG[c8[..., 1]]
    cell[..., 14] = 59
    cell[..., 15:18] = DIG[c8[..., 2]]
    cell[..., 18] = 109  # 'm'
    cell[..., 19] = RAMP[idx]
    buf[:, -2] = 13  # \r
    buf[:, -1] = 10  # \n
    return buf.tobytes()


# ───────────────────────────── утилиты ────────────────────────────────────
def pal(t, a, b, c, d):
    """Косинусная палитра Иниго Квилеса: a + b·cos(2π(c·t + d))."""
    t = np.asarray(t)[..., None]
    return np.asarray(a) + np.asarray(b) * np.cos(TAU * (np.asarray(c) * t + np.asarray(d)))


def smoothstep(e0, e1, x):
    x = np.clip((x - e0) / (e1 - e0), 0.0, 1.0)
    return x * x * (3 - 2 * x)


def mix(a, b, k):
    k = np.asarray(k)
    if k.ndim >= 2:  # маска HxW → HxWx1 для цветов
        k = k[..., None]
    return a + (b - a) * k


# ────────────────────────────── сцены ─────────────────────────────────────
class Scene:
    name = "scene"

    def reset(self, X, Y):
        pass

    def render(self, X, Y, t):
        raise NotImplementedError


class Plasma(Scene):
    name = "Plasma — сумма синусов"

    def render(self, X, Y, t):
        x, y = X * 3.0, Y * 3.0
        v = np.sin(x + t)
        v += np.sin((y + t) * 0.5)
        v += np.sin((x + y + t) * 0.5)
        cx = x + 2.0 * math.sin(t / 3.0)
        cy = y + 2.0 * math.cos(t / 2.0)
        v += np.sin(np.sqrt(cx * cx + cy * cy + 1.0) + t)
        v *= 0.25
        I = 0.25 + 0.75 * (0.5 + 0.5 * np.sin(v * TAU * 1.5 + t))
        C = pal(v * 0.7 + t * 0.05, [.5, .5, .5], [.5, .5, .5], [1, 1, 1], [0.0, .33, .67])
        return I, C


class Julia(Scene):
    name = "Julia set — c = 0.7885·e^(iωt)"
    MAXIT = 70

    def render(self, X, Y, t):
        zoom = 1.35 + 0.25 * math.sin(t * 0.17)
        z = (X * zoom) + 1j * (Y * zoom)
        c = 0.7885 * complex(math.cos(t * 0.23), math.sin(t * 0.23))
        n = np.full(z.shape, float(self.MAXIT))
        alive = np.ones(z.shape, bool)
        idx = np.flatnonzero(alive)
        zf = z.ravel().copy()
        nf = n.ravel()
        zz = zf[idx]
        for i in range(self.MAXIT):
            zz = zz * zz + c
            a2 = zz.real * zz.real + zz.imag * zz.imag
            esc = a2 > 256.0
            if esc.any():
                e = idx[esc]
                nf[e] = i + 1 - np.log2(np.log(np.sqrt(a2[esc])))
                keep = ~esc
                idx, zz = idx[keep], zz[keep]
                if idx.size == 0:
                    break
        n = nf.reshape(z.shape)
        inside = n >= self.MAXIT
        s = np.clip(n / self.MAXIT, 0.0, 1.0)
        I = np.where(inside, 0.0, np.sqrt(s) * 1.7)
        C = pal(n * 0.035 + t * 0.04, [.5, .5, .5], [.5, .5, .5], [1.0, 1.0, 1.0], [0.0, 0.10, 0.20])
        return I, C


class RayMarch(Scene):
    name = "Raymarching SDF — тор ∪ сфера (smooth-min)"

    def sdf(self, px, py, pz, t):
        # вращаем пространство
        a, b = t * 0.7, t * 0.45
        ca, sa, cb, sb = math.cos(a), math.sin(a), math.cos(b), math.sin(b)
        x = px * ca - pz * sa
        z = px * sa + pz * ca
        y = py * cb - z * sb
        z = py * sb + z * cb
        # скрученный тор
        k = 1.2 * math.sin(t * 0.6)
        ang = y * k
        cw, sw = np.cos(ang), np.sin(ang)
        x, z = x * cw - z * sw, x * sw + z * cw
        qx = np.sqrt(x * x + z * z) - 1.0
        d1 = np.sqrt(qx * qx + y * y) - 0.38
        # орбитальная сфера
        sx = px - 1.25 * math.sin(t * 1.1)
        sy = py - 0.8 * math.cos(t * 0.8)
        sz = pz - 0.6 * math.sin(t * 0.5)
        d2 = np.sqrt(sx * sx + sy * sy + sz * sz) - 0.5
        # smooth min
        kk = 0.45
        h = np.clip(0.5 + 0.5 * (d2 - d1) / kk, 0, 1)
        d = d2 + (d1 - d2) * h - kk * h * (1 - h)
        # гироидная рябь
        d += 0.02 * np.sin(px * 8 + t) * np.sin(py * 8) * np.sin(pz * 8)
        return d

    def render(self, X, Y, t):
        ro = (0.0, 0.0, -3.4)
        rdx, rdy, rdz = X, Y, np.full_like(X, 1.5)
        inv = 1.0 / np.sqrt(rdx * rdx + rdy * rdy + rdz * rdz)
        rdx, rdy, rdz = rdx * inv, rdy * inv, rdz * inv
        # марширую только «живые» лучи (компактный список индексов) — так в разы быстрее
        T = np.zeros(X.size)
        steps = np.zeros(X.size)
        fx, fy, fz = rdx.ravel(), rdy.ravel(), rdz.ravel()
        idx = np.arange(X.size)
        Ti = T.copy()
        for i in range(48):
            dx, dy, dz = fx[idx], fy[idx], fz[idx]
            d = self.sdf(ro[0] + dx * Ti, ro[1] + dy * Ti, ro[2] + dz * Ti, t)
            Ti = Ti + d * 0.9
            steps[idx] += 1
            T[idx] = Ti
            keep = (d > 0.002) & (Ti < 8.0)
            idx, Ti = idx[keep], Ti[keep]
            if idx.size == 0:
                break
        T = T.reshape(X.shape)
        steps = steps.reshape(X.shape)
        hit = T < 8.0
        px, py, pz = ro[0] + rdx * T, ro[1] + rdy * T, ro[2] + rdz * T
        e = 0.003
        # нормаль через тетраэдр
        d0 = self.sdf(px + e, py - e, pz - e, t)
        d1 = self.sdf(px - e, py - e, pz + e, t)
        d2 = self.sdf(px - e, py + e, pz - e, t)
        d3 = self.sdf(px + e, py + e, pz + e, t)
        nx = d0 - d1 - d2 + d3
        ny = -d0 - d1 + d2 + d3
        nz = -d0 + d1 - d2 + d3
        ni = 1.0 / (np.sqrt(nx * nx + ny * ny + nz * nz) + 1e-9)
        nx, ny, nz = nx * ni, ny * ni, nz * ni
        L = np.array([0.6, 0.7, -0.5]); L /= np.linalg.norm(L)
        diff = np.clip(nx * L[0] + ny * L[1] + nz * L[2], 0, 1)
        ndr = nx * rdx + ny * rdy + nz * rdz
        rx, ry, rz = rdx - 2 * ndr * nx, rdy - 2 * ndr * ny, rdz - 2 * ndr * nz
        spec = np.clip(rx * L[0] + ry * L[1] + rz * L[2], 0, 1) ** 24
        fres = (1.0 + np.clip(ndr, -1, 0)) ** 3
        ao = 1.0 - steps / 48.0
        light = (0.12 + 0.75 * diff) * ao + 0.6 * spec + 0.35 * fres
        base = pal(ndr * 0.6 + py * 0.25 + t * 0.07, [.5, .5, .5], [.5, .5, .5], [1, 1, 1], [0.0, .33, .67])
        C = base * (0.35 + 0.65 * diff[..., None]) + spec[..., None] + 0.4 * fres[..., None] * np.array([.4, .7, 1.0])
        # фон — тусклая сетка звёзд
        if getattr(self, "stars", None) is None or self.stars.shape != X.shape:
            self.stars = np.random.default_rng(7).random(X.shape)
        tw = 0.5 + 0.5 * np.sin(t * 3.0 + self.stars * 60.0)  # мерцание
        stars = np.where(self.stars > 0.985, 0.1 + 0.25 * tw, 0.0)
        I = np.where(hit, np.clip(light * 1.15, 0, 1), stars)
        C = np.where(hit[..., None], C, np.array([0.4, 0.5, 0.8]))
        return I, C


class Tunnel(Scene):
    name = "Tunnel — полярные координаты 1/r"

    def render(self, X, Y, t):
        x = X - 0.35 * math.sin(t * 0.7)
        y = Y - 0.25 * math.cos(t * 0.53)
        r = np.sqrt(x * x + y * y) + 1e-4
        a = np.arctan2(y, x)
        u = 0.5 / r + t * 1.2
        v = a / math.pi * 3.0 + 0.35 / r * math.sin(t * 0.4) + t * 0.15
        s = np.sin(u * TAU) * np.sin(v * TAU)
        stripes = 0.5 + 0.5 * np.sin(u * TAU * 4.0)
        fog = smoothstep(0.02, 0.9, r)
        I = (0.55 + 0.45 * np.sign(s) * np.abs(s) ** 0.5) * (0.6 + 0.4 * stripes) * fog
        C = pal(u * 0.08 + v * 0.03, [.5, .5, .5], [.5, .5, .5], [1.0, 0.7, 0.4], [0.0, 0.15, 0.20])
        C = C * (0.3 + 0.7 * fog[..., None])
        return I, C


class Lorenz(Scene):
    name = "Lorenz attractor — 40 000 частиц"
    N = 40000

    def reset(self, X, Y):
        H, W = X.shape
        rng = np.random.default_rng(1)
        p = rng.normal(0, 1, (3, self.N)) + np.array([[1.0], [1.0], [25.0]])
        for _ in range(400):
            p, _ = self.step(p, 0.01)
        self.p = p
        self.acc = np.zeros(H * W)
        self.col = np.zeros((3, H * W))
        self.shape = (H, W)

    @staticmethod
    def step(p, dt, s=10.0, r=28.0, b=8.0 / 3.0):
        x, y, z = p
        dx = s * (y - x)
        dy = x * (r - z) - y
        dz = x * y - b * z
        return np.stack((x + dx * dt, y + dy * dt, z + dz * dt)), np.sqrt(dx * dx + dy * dy + dz * dz)

    def render(self, X, Y, t):
        if getattr(self, "shape", None) != X.shape:
            self.reset(X, Y)
        H, W = self.shape
        for _ in range(2):
            self.p, speed = self.step(self.p, 0.0035)
        x, y, z = self.p
        ang = t * 0.25
        sx = x * math.cos(ang) - y * math.sin(ang)
        scale = H / 56.0
        col = (sx * scale * 2.0 + W / 2).astype(np.intp)
        row = (H - (z - 2.0) * scale * 0.98).astype(np.intp)
        ok = (col >= 0) & (col < W) & (row >= 0) & (row < H)
        k = row[ok] * W + col[ok]
        hue = np.clip(speed[ok] / 180.0, 0, 1)
        rgb = pal(hue * 0.8 + 0.55 + t * 0.02, [.5, .5, .5], [.5, .5, .5], [1, 1, 1], [0.0, .33, .67]).T
        cnt = np.bincount(k, minlength=H * W)
        decay = 0.82
        self.acc = self.acc * decay + cnt
        for c in range(3):
            self.col[c] = self.col[c] * decay + np.bincount(k, weights=rgb[c], minlength=H * W)
        I = np.log1p(self.acc) / math.log1p(max(self.acc.max(), 1.0))  # лог-тонмаппинг
        C = (self.col / (self.acc + 1e-9)).T * (0.35 + 0.9 * I[:, None])
        return I.reshape(H, W), C.reshape(H, W, 3)


class DomainWarp(Scene):
    name = "Domain warping — fbm(p + fbm(p + fbm(p)))"

    @staticmethod
    def noise(x, y):
        ix, iy = np.floor(x), np.floor(y)
        fx, fy = x - ix, y - iy
        ux, uy = fx * fx * (3 - 2 * fx), fy * fy * (3 - 2 * fy)

        def h(i, j):
            v = np.sin(i * 127.1 + j * 311.7) * 43758.5453
            return v - np.floor(v)

        a, b = h(ix, iy), h(ix + 1, iy)
        c, d = h(ix, iy + 1), h(ix + 1, iy + 1)
        return a + (b - a) * ux + (c - a) * uy + (a - b - c + d) * ux * uy

    def fbm(self, x, y):
        f, amp = 0.0, 0.5
        for _ in range(4):
            f = f + amp * self.noise(x, y)
            x, y = 1.6 * x + 1.2 * y + 3.1, -1.2 * x + 1.6 * y + 1.7
            amp *= 0.5
        return f

    def render(self, X, Y, t):
        x, y = X * 0.9 + 3.0, Y * 0.9
        qx = self.fbm(x + 0.05 * t, y)
        qy = self.fbm(x + 5.2, y + 1.3 - 0.04 * t)
        rx = self.fbm(x + 4 * qx + 1.7 + 0.15 * t, y + 4 * qy + 9.2)
        ry = self.fbm(x + 4 * qx + 8.3, y + 4 * qy + 2.8 + 0.126 * t)
        f = self.fbm(x + 4 * rx, y + 4 * ry)
        C = mix(np.array([0.10, 0.62, 0.67]), np.array([0.67, 0.67, 0.50]), np.clip(f * f * 4, 0, 1))
        C = mix(C, np.array([0.0, 0.0, 0.16]), np.clip(np.hypot(qx, qy), 0, 1))
        C = mix(C, np.array([0.67, 1.0, 1.0]), np.clip(np.abs(rx), 0, 1))
        C = C * (f * f * f + 0.6 * f * f + 0.5 * f)[..., None] * 1.8
        I = np.clip((f - 0.2) * 1.7, 0, 1) ** 1.1
        return I, C


class Waves(Scene):
    name = "Interference — 5 волновых источников"

    def render(self, X, Y, t):
        v = np.zeros_like(X)
        for i in range(5):
            ph = i * TAU / 5
            sx = 1.1 * math.sin(t * 0.31 + ph) * (X.max() / 1.3)
            sy = 0.7 * math.cos(t * 0.23 * (1 + i * 0.15) + ph)
            r = np.sqrt((X - sx) ** 2 + (Y - sy) ** 2)
            v += np.sin(r * 18.0 - t * 4.0 + ph) / (1.0 + r * 3.0)
        v = np.tanh(v * 0.9)
        I = np.abs(v) ** 0.7
        pos = np.array([0.15, 0.85, 1.0])
        neg = np.array([1.0, 0.25, 0.6])
        C = mix(neg, pos, 0.5 + 0.5 * v) * (0.4 + 0.8 * I[..., None])
        return I, C


class Spiral(Scene):
    name = "Log-spiral galaxy — r = e^(kθ)"

    def render(self, X, Y, t):
        r = np.sqrt(X * X + Y * Y) + 1e-6
        a = np.arctan2(Y, X)
        arms = 3
        k = 0.35
        phase = arms * (a - np.log(r) / k) - t * 1.3
        band = 0.5 + 0.5 * np.cos(phase)
        band = band ** 3
        # мелкая «звёздная пыль»
        dust = 0.5 + 0.5 * np.sin(X * 53 + np.sin(Y * 41 + t)) * np.sin(Y * 61 - t * 0.7)
        core = np.exp(-r * 4.0)
        fall = np.exp(-r * 0.9)
        I = np.clip(band * fall * (0.6 + 0.4 * dust) + core * 1.2, 0, 1)
        C = pal(r * 0.6 - t * 0.05 + band * 0.15, [.5, .5, .5], [.5, .5, .5], [1.0, 1.0, 0.5], [0.8, 0.9, 0.3])
        C = mix(C, np.array([1.0, 0.95, 0.85]), np.clip(core * 1.5, 0, 1))
        return I, C


SCENES = [Plasma(), Julia(), RayMarch(), Tunnel(), Lorenz(), DomainWarp(), Waves(), Spiral()]


# ───────────────────────────── основной цикл ──────────────────────────────
def grid(W, H):
    # клетка терминала примерно в 2 раза выше ширины → компенсируем
    ys = (np.arange(H) - H / 2 + 0.5) / (H / 2)
    xs = (np.arange(W) - W / 2 + 0.5) / H
    X, Y = np.meshgrid(xs, -ys)
    return X, Y


def read_keys(fd):
    keys = []
    while select.select([fd], [], [], 0)[0]:
        data = os.read(fd, 64)
        if not data:
            break
        i = 0
        while i < len(data):
            if data[i:i + 3] in (b"\x1b[C", b"\x1b[D", b"\x1b[A", b"\x1b[B"):
                keys.append(data[i:i + 3].decode())
                i += 3
            else:
                keys.append(chr(data[i]))
                i += 1
    return keys


def main():
    import argparse

    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("-s", "--scene", type=int, default=1, help="номер стартовой сцены (1..%d)" % len(SCENES))
    ap.add_argument("--fps", type=float, default=60.0, help="ограничение FPS")
    ap.add_argument("--auto", type=float, default=0.0, help="автосмена сцен каждые N секунд")
    args = ap.parse_args()

    out = sys.stdout.buffer
    fd = sys.stdin.fileno()
    old = termios.tcgetattr(fd)
    tty.setcbreak(fd)
    out.write(b"\x1b[?1049h\x1b[?25l\x1b[2J")
    out.flush()

    si = max(0, min(len(SCENES) - 1, args.scene - 1))
    auto = args.auto > 0
    auto_period = args.auto if auto else 15.0
    paused = False
    speed = 1.0
    t = 0.0
    scene_clock = 0.0
    size = None
    fps = 0.0
    last = time.perf_counter()
    try:
        while True:
            for k in read_keys(fd):
                if k in ("q", "\x1b"):
                    return
                elif k in ("\x1b[C", "n", "l"):
                    si = (si + 1) % len(SCENES); t = 0.0; scene_clock = 0.0
                elif k in ("\x1b[D", "p", "h"):
                    si = (si - 1) % len(SCENES); t = 0.0; scene_clock = 0.0
                elif k.isdigit() and 1 <= int(k) <= len(SCENES):
                    si = int(k) - 1; t = 0.0; scene_clock = 0.0
                elif k == " ":
                    paused = not paused
                elif k == "a":
                    auto = not auto
                elif k in ("+", "="):
                    speed = min(speed * 1.25, 8.0)
                elif k in ("-", "_"):
                    speed = max(speed / 1.25, 0.05)

            cols, lines = shutil.get_terminal_size((80, 24))
            if (cols, lines) != size:
                size = (cols, lines)
                W, H = cols, max(lines - 1, 2)
                X, Y = grid(W, H)
                for s in SCENES:
                    s.reset(X, Y)
                out.write(b"\x1b[2J")

            now = time.perf_counter()
            dt = now - last
            last = now
            fps = fps * 0.9 + (1.0 / max(dt, 1e-6)) * 0.1
            if not paused:
                t += dt * speed
                scene_clock += dt
            if auto and scene_clock > auto_period:
                si = (si + 1) % len(SCENES); t = 0.0; scene_clock = 0.0

            scene = SCENES[si]
            I, C = scene.render(X, Y, t)
            frame = encode(I, C)

            status = f" [{si + 1}/{len(SCENES)}] {scene.name}  │ {fps:4.0f} fps │ ×{speed:.2f}{' │ ПАУЗА' if paused else ''}{' │ auto' if auto else ''}  │ ←/→ сцена  space пауза  a авто  +/- скорость  q выход"
            status = status[:W].ljust(W)
            out.write(b"\x1b[H" + frame + b"\x1b[0m\x1b[48;2;20;20;30m\x1b[38;2;180;180;200m" + status.encode() + b"\x1b[0m")
            out.flush()

            spent = time.perf_counter() - now
            wait = 1.0 / args.fps - spent
            if wait > 0:
                time.sleep(wait)
    except KeyboardInterrupt:
        pass
    finally:
        out.write(b"\x1b[0m\x1b[?25h\x1b[?1049l")
        out.flush()
        termios.tcsetattr(fd, termios.TCSADRAIN, old)


if __name__ == "__main__":
    main()
