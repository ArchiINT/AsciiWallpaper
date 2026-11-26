#!/usr/bin/env python3
"""
cyberpunk_city.py — ночной неоновый город под дождём.

  Мышь:  курсор — неоновый фонарь с энергетическим «зонтом»: подсвечивает
         дома, дождь обтекает его. Движение мыши даёт параллакс слоёв.
  Клик:  глитч.     Колесо: ветер.
  r — сила дождя    p — авто-панорама вкл/выкл    space — пауза    q — выход
"""
import math

import numpy as np

from ascii_engine import CH, Canvas, bloom, fbm, hsv, mix, run, smoothstep

WORDS = ["BAR", "HOTEL", "NEON", "RAMEN", "CYBER", "OPEN", "24H", "SUSHI", "CLUB",
         "TECH", "ZONE", "VOID", "NOODLE", "KARAOKE", "PACHINKO", "SAKE", "DATA", "LOVE"]
NEON = [(1.0, 0.15, 0.6), (0.1, 0.9, 1.0), (0.75, 0.3, 1.0), (1.0, 0.85, 0.2),
        (0.2, 1.0, 0.55), (1.0, 0.4, 0.15)]
WINCOL = [(1.0, 0.8, 0.45), (0.55, 0.85, 1.0), (1.0, 0.55, 0.85), (0.8, 1.0, 0.85)]
WIN_CH = [CH("▪"), CH("="), CH("¦")]
FOG = np.array([0.32, 0.10, 0.34], np.float32)


class Layer:
    """Полоса зданий шириной LW (зациклена), рисуется со сдвигом — параллакс."""

    def __init__(self, rng, LW, H, ground, hmin, hmax, wmin, wmax, gap, base,
                 fogk, lit, neon_prob, win_bright, beacon_prob, parallax):
        self.LW, self.parallax = LW, parallax
        self.solid = np.zeros((H, LW), bool)
        self.glyph = np.zeros((H, LW), bool)
        self.ch = np.zeros((H, LW), np.int32)
        self.fg = np.zeros((H, LW, 3), np.float32)
        self.bg = np.zeros((H, LW, 3), np.float32)
        self.em = np.zeros((H, LW, 3), np.float32)
        self.signs, beacons, flick = [], [], []
        x = int(rng.integers(0, gap + 1))
        while x < LW - 2:
            bw = int(min(rng.integers(wmin, wmax + 1), LW - x))
            bh = int(rng.integers(hmin, hmax + 1))
            top = max(ground - bh, 2)
            col = np.array(base, np.float32) * rng.uniform(0.75, 1.3)
            rows = np.arange(top, ground)
            hz = (((rows - top) / max(ground - top, 1)) ** 2 * fogk).astype(np.float32)
            body = col[None] * (1 - hz[:, None]) + FOG[None] * hz[:, None]
            self.solid[top:ground, x:x + bw] = True
            self.bg[top:ground, x:x + bw] = body[:, None, :]
            # освещённая грань — правый край чуть светлее (свет от неона снизу)
            self.bg[top:ground, x + bw - 1] *= 1.35

            # окна
            ys, xs = np.arange(top + 1, ground - 1), np.arange(x + 1, x + bw - 1)
            if len(ys) and len(xs):
                YY, XX = np.meshgrid(ys, xs, indexing="ij")
                style = int(rng.integers(0, 3))
                if style == 0:
                    pat = ((YY - top) % 2 == 1) & ((XX - x) % 2 == 1)
                elif style == 1:
                    pat = (YY - top) % 3 == 1
                else:
                    pat = ((XX - x) % 3 == 1) & ((YY - top) % 2 == 1)
                plit = lit * rng.uniform(0.2, 1.7)
                litm = pat & (rng.random(pat.shape) < plit)
                dark = pat & ~litm
                wc = np.array(WINCOL[int(rng.integers(len(WINCOL)))], np.float32)
                self.glyph[YY[pat], XX[pat]] = True
                self.ch[YY[pat], XX[pat]] = WIN_CH[style]
                ly, lx = YY[litm], XX[litm]
                k = rng.uniform(0.5, 1.0, len(ly))[:, None].astype(np.float32)
                self.fg[ly, lx] = wc * k * win_bright
                self.em[ly, lx] = wc * k * win_bright * 0.12
                self.fg[YY[dark], XX[dark]] = self.bg[YY[dark], XX[dark]] * 1.8 + 0.02
                # часть окон мигает
                fm = rng.random(len(ly)) < 0.04
                for yy, xx in zip(ly[fm], lx[fm]):
                    flick.append((yy, xx, *(wc * win_bright), rng.uniform(0, 100), rng.uniform(0.3, 3)))

            # крыша: антенна с огоньком / надстройка
            r = rng.random()
            if r < beacon_prob and bw >= 3:
                ah = int(rng.integers(2, 6))
                ax = x + bw // 2
                y0 = max(top - ah, 1)
                self.glyph[y0:top, ax] = True
                self.ch[y0:top, ax] = CH("|")
                self.fg[y0:top, ax] = (0.22, 0.18, 0.28)
                beacons.append((y0 - 1, ax, rng.uniform(0, 6)))
            elif r < 0.55 and bw >= 5:
                sh = int(rng.integers(1, 4))
                inset = int(rng.integers(1, max(2, bw // 3)))
                t2 = max(top - sh, 2)
                self.solid[t2:top, x + inset:x + bw - inset] = True
                self.bg[t2:top, x + inset:x + bw - inset] = body[0]

            # неоновая вывеска
            if neon_prob and rng.random() < neon_prob and bh >= 6:
                word = WORDS[int(rng.integers(len(WORDS)))]
                color = NEON[int(rng.integers(len(NEON)))]
                if rng.random() < 0.6 and len(word) <= bh - 3:  # вертикальная
                    sx = x + (bw - 1 if rng.random() < 0.5 else 0)
                    sy = top + 2
                    pys = np.arange(sy, sy + len(word))
                    pxs = np.full(len(word), sx)
                elif len(word) <= bw - 2:  # горизонтальная
                    sx = x + (bw - len(word)) // 2
                    sy = top + 1 + int(rng.integers(0, max(1, min(4, bh - 2))))
                    pys = np.full(len(word), sy)
                    pxs = np.arange(sx, sx + len(word))
                else:
                    pys = None
                if pys is not None:
                    self.glyph[pys, pxs] = True
                    self.ch[pys, pxs] = CH.many(word)
                    self.signs.append((pys, pxs, np.array(color, np.float32),
                                       rng.uniform(0, 50), int(rng.integers(0, 3))))
            x += bw + int(rng.integers(0, gap + 1))
        self.beacons = np.array(beacons, np.float64).reshape(-1, 3)
        self.flick = np.array(flick, np.float64).reshape(-1, 7)

    def compose(self, cv, E, off, t):
        W = cv.W
        cols = (np.arange(W) + int(off)) % self.LW
        solid, glyph = self.solid[:, cols], self.glyph[:, cols]
        cv.bg[:] = np.where(solid[..., None], self.bg[:, cols], cv.bg)
        cv.ch[:] = np.where(glyph, self.ch[:, cols], np.where(solid, 0, cv.ch))
        cv.fg[:] = np.where(glyph[..., None], self.fg[:, cols], cv.fg)
        E += self.em[:, cols]

        def screen(xs):
            sx = (np.asarray(xs) - int(off)) % self.LW
            return sx, sx < W

        # мигающие окна
        if len(self.flick):
            fy, fx = self.flick[:, 0].astype(int), self.flick[:, 1].astype(int)
            sx, ok = screen(fx)
            on = np.sin(t * self.flick[:, 6] + self.flick[:, 5]) > 0.2
            sel = ok & ~on
            cv.fg[fy[sel], sx[sel]] *= 0.12
        # огни на антеннах
        if len(self.beacons):
            by, bx = self.beacons[:, 0].astype(int), self.beacons[:, 1].astype(int)
            sx, ok = screen(bx)
            on = (np.sin(t * 2.2 + self.beacons[:, 2]) > 0.5) & ok & (by >= 0)
            cv.ch[by[on], sx[on]] = CH("•")
            cv.fg[by[on], sx[on]] = (1.0, 0.15, 0.1)
            E[by[on], sx[on]] += (1.4, 0.1, 0.05)
        # неон
        for pys, pxs, color, ph, mode in self.signs:
            sx, ok = screen(pxs)
            if not ok.any():
                continue
            n = len(pys)
            if mode == 0:  # ровный, иногда «сбоит»
                on = np.full(n, (math.sin(t * 13 + ph) * math.sin(t * 7.3 + ph * 2)) > -0.75)
            elif mode == 1:  # мигает целиком
                on = np.full(n, math.sin(t * 1.7 + ph) > -0.4)
            else:  # бегущий огонь по буквам
                on = ((t * 6 + ph - np.arange(n)) % (n + 4)) < n
            k = np.where(on, 1.0, 0.13)[:, None]
            yy, xx = pys[ok], sx[ok]
            cv.fg[yy, xx] = color * k[ok] + 0.25 * k[ok]
            E[yy, xx] += color * k[ok] * 1.3


class City:
    def __init__(self, W, H):
        self.W, self.H = W, H
        rng = np.random.default_rng(2087)
        self.ground = g = max(int(H * 0.80), H - 12)
        self.cv = Canvas(W, H)
        self.Y, self.X = np.mgrid[0:H, 0:W].astype(np.float32)

        # небо
        y = (np.arange(H, dtype=np.float32) / g)[:, None]  # (H,1) → цвета (H,3)
        top = np.array([0.02, 0.01, 0.06], np.float32)
        mid = np.array([0.10, 0.03, 0.17], np.float32)
        hor = np.array([0.42, 0.11, 0.33], np.float32)
        a = top + (mid - top) * (y / 0.55).clip(0, 1) ** 1.2
        b = mid + (hor - mid) * ((y - 0.55) / 0.45).clip(0, 1) ** 1.6
        sky = np.where(y < 0.55, a, b)  # (H,3)
        self.sky = np.broadcast_to(sky[:, None, :], (H, W, 3)).astype(np.float32).copy()

        # облака: fbm-текстура вдвое шире экрана, скроллится
        cy, cx = np.mgrid[0:H, 0:W * 2].astype(np.float32)
        self.cloud_W = W * 2
        tex = fbm(cx * 0.035, cy * 0.11, 5, seed=3.0)
        vert = smoothstep(0.75, 0.05, cy / g)
        self.clouds = (smoothstep(0.48, 0.78, tex) * vert).astype(np.float32)

        # слои зданий: дальний → ближний
        self.layers = [
            Layer(rng, W * 3, H, g, int(H * .18), int(H * .42), 3, 8, 1, (0.10, 0.05, 0.16), 0.95, 0.10, 0.0, 0.45, 0.25, 0.15),
            Layer(rng, W * 3, H, g, int(H * .25), int(H * .62), 4, 11, 2, (0.05, 0.03, 0.10), 0.75, 0.22, 0.35, 0.8, 0.30, 0.4),
            Layer(rng, W * 3, H, g, int(H * .35), int(H * .78), 5, 14, 14, (0.025, 0.015, 0.05), 0.55, 0.28, 0.75, 1.0, 0.2, 1.0),
        ]

        # летающие машины: (строка, направление, скорость, глубина 0..1)
        self.lanes = []
        for i, fy in enumerate(np.linspace(0.22, 0.6, 6)):
            d = 1 if i % 2 else -1
            depth = 0.35 if i in (0, 3) else 1.0
            n = int(rng.integers(2, 5))
            self.lanes.append(dict(y=int(g * fy), dir=d, speed=rng.uniform(10, 26) * (0.5 + depth * 0.5),
                                   depth=depth, xs=rng.uniform(0, W + 40, n)))

        # машины на дороге
        sh = H - g
        self.road = [
            dict(y=g + max(2, sh // 3), dir=-1, speed=14.0, xs=rng.uniform(0, W + 30, max(2, W // 45)),
                 col=[hsv(rng.random(), .5, .35) for _ in range(8)], scale=0.7),
            dict(y=H - 2, dir=1, speed=22.0, xs=rng.uniform(0, W + 30, max(2, W // 40)),
                 col=[hsv(rng.random(), .6, .45) for _ in range(8)], scale=1.0),
        ]

        # дождь
        self.rain_levels = [0.0, 0.025, 0.06, 0.11]
        self.rain_level = 2
        self.rng = rng
        self.drops = self._make_drops(int(W * H * self.rain_levels[-1]))
        self.splash = np.zeros((0, 4))  # x, y, возраст, глубина
        self.wind = -0.25
        self.pan = True
        self.cam = 0.0
        self.mxs, self.mys = W * 0.5, H * 0.4
        self.glitch = 0.0
        self.mouse_seen = False

    def _make_drops(self, n):
        r = self.rng
        z = r.random(n) ** 1.5
        return dict(x=r.uniform(-self.W * .3, self.W * 1.3, n), y=r.uniform(-self.H, self.H, n), z=z,
                    land=self.ground + (self.H - 1 - self.ground) * z * r.uniform(0.8, 1.0, n))

    # ─────────────────────────────────────────────────────────────────────
    def frame(self, t, dt, inp):
        W, H, g, cv = self.W, self.H, self.ground, self.cv
        for k in inp.keys:
            if k == "r":
                self.rain_level = (self.rain_level + 1) % len(self.rain_levels)
            elif k == "p":
                self.pan = not self.pan
        self.wind = float(np.clip(self.wind - inp.wheel * 0.08, -0.9, 0.9))
        if inp.clicks:
            self.glitch = 0.45
        if inp.mx is not None:
            self.mouse_seen = True
            a = min(1.0, dt * 12)
            self.mxs += (inp.mx - self.mxs) * a
            self.mys += (inp.my - self.mys) * a
        mx, my = self.mxs, self.mys
        if self.pan:
            self.cam += dt * 2.5

        E = np.zeros((H, W, 3), np.float32)  # карта свечения → bloom
        cv.ch[:] = 0
        cv.fg[:] = 0
        cv.bg[:] = self.sky

        # луна
        par = (mx / W - 0.5) if self.mouse_seen else 0.0
        mcx, mcy, R = W * 0.78 - par * 2, H * 0.17, max(3.0, H * 0.10)
        d = np.sqrt(((self.X - mcx) * 0.5) ** 2 + (self.Y - mcy) ** 2)
        moon = np.array([1.0, 0.62, 0.82], np.float32)
        cv.bg += moon * (0.22 * np.exp(-np.maximum(d - R, 0) / (R * 0.9)))[..., None]
        disc = d < R
        tex = 0.75 + 0.25 * np.sin(self.X * 0.9 + self.Y * 1.7) * np.sin(self.X * 0.4 - self.Y * 2.3)
        cv.bg[disc] = (moon * 0.75) * tex[disc][:, None]

        # облака, подсвеченные городом снизу
        ccols = (np.arange(W) + int(t * 1.6 + self.cam * 0.05)) % self.cloud_W
        cd = self.clouds[:, ccols]
        ccol = np.array([0.07, 0.025, 0.10], np.float32) + np.array([0.30, 0.07, 0.22], np.float32) * (self.Y / g)[..., None]
        cv.bg[:] = mix(cv.bg, ccol, cd * 0.88)

        # прожекторы
        for ox, ph, col in ((0.22, 0.0, (0.35, 0.45, 0.7)), (0.63, 2.0, (0.6, 0.3, 0.6))):
            th = 0.55 * math.sin(t * 0.33 + ph)
            dx = (self.X[:g] - W * ox) * 0.5
            dy = g - self.Y[:g]
            ang = np.arctan2(dx, dy) - th
            beam = np.exp(-(ang / 0.03) ** 2) * np.exp(-dy / (g * 0.9)) * (1 + 2.5 * cd[:g])
            cv.bg[:g] += np.array(col, np.float32) * beam[..., None] * 0.22

        # здания и летающие машины между слоями
        poff = par * 40
        for li, L in enumerate(self.layers):
            L.compose(cv, E, self.cam * L.parallax * 4 + poff * L.parallax, t)
            if li == 0:
                self._flyers(cv, E, dt, far=True)
            if li == 1:
                self._flyers(cv, E, dt, far=False)

        # мокрая улица с отражениями
        self._street(cv, E, t, dt)

        # свет курсора
        if self.mouse_seen:
            lc = np.array(hsv(0.83 + 0.12 * math.sin(t * 0.7), 0.8, 1.0), np.float32)
            dd = ((self.X - mx) * 0.5) ** 2 + (self.Y - my) ** 2
            L = np.exp(-dd / (H * 0.16) ** 2)[..., None]
            cv.bg += lc * L * 0.28
            cv.fg += lc * L * 0.55 * (cv.ch != 0)[..., None]
            iy, ix = int(np.clip(my, 0, H - 1)), int(np.clip(mx, 0, W - 1))
            E[iy, ix] += lc * 3.0

        # bloom: свечение неона, фар и окон
        B = bloom(E, max(2, W // 60), max(1, H // 40))
        cv.bg += B * 0.9
        cv.fg += B * 0.6

        self._rain(cv, B, t, dt, mx, my)

        if self.glitch > 0:
            self._do_glitch(cv, t)
            self.glitch -= dt
        return cv

    # ─────────────────────────────────────────────────────────────────────
    def _flyers(self, cv, E, dt, far):
        W = self.W
        for ln in self.lanes:
            if (ln["depth"] < 0.5) != far:
                continue
            ln["xs"] += ln["dir"] * ln["speed"] * dt
            ln["xs"][ln["xs"] > W + 25] -= W + 50
            ln["xs"][ln["xs"] < -25] += W + 50
            y, dpt, dr = ln["y"], ln["depth"], ln["dir"]
            for x in ln["xs"].astype(int):
                # светящийся шлейф (длинная выдержка)
                for i in range(1, 12):
                    tx = x - dr * (i + 2)
                    if 0 <= tx < W:
                        E[y, tx] += np.array((0.9, 0.2, 0.5) if dr > 0 else (0.2, 0.6, 1.0)) * 0.10 * dpt * (1 - i / 12)
                cells = [(x - dr * 2, "=", (1.0, 0.15, 0.1), (1.2, 0.1, 0.05)),
                         (x - dr, "▀", (0.3, 0.25, 0.38), None),
                         (x, "•", (1.0, 0.95, 0.8), (1.5, 1.3, 1.0))]
                for cx, c, fg, em in cells:
                    if 0 <= cx < W:
                        if far:
                            c = "·" if em is not None else " "
                        cv.ch[y, cx] = CH(c)
                        cv.fg[y, cx] = np.array(fg) * (0.5 + 0.5 * dpt)
                        if em is not None:
                            E[y, cx] += np.array(em) * dpt

    def _street(self, cv, E, t, dt):
        W, H, g = self.W, self.H, self.ground
        sh = H - g
        # отражение: строка g+k ← строка g-k, с рябью
        k = np.arange(1, sh)
        src = np.clip(g - k, 0, H - 1)
        ripple = np.round(np.sin(k * 1.3 + t * 2.7) * (0.5 + 1.5 * k / sh)).astype(int)
        cols = (np.arange(W)[None, :] - ripple[:, None]) % W
        sbg = cv.bg[src[:, None], cols]
        sfg = cv.fg[src[:, None], cols] * (cv.ch[src[:, None], cols] != 0)[..., None]
        fade = (0.85 - 0.45 * k / sh)[:, None, None].astype(np.float32)
        road = np.array([0.02, 0.015, 0.035], np.float32)
        cv.bg[g + 1:] = road + sbg * fade * 0.7
        lum = sfg.max(-1) * fade[..., 0]
        rch = np.where(lum > 0.25, CH("≈"), np.where(lum > 0.1, CH("~"), np.where(lum > 0.05, CH("-"), 0)))
        cv.ch[g + 1:] = rch
        cv.fg[g + 1:] = sfg * fade * 1.3
        E[g + 1:] += E[src[:, None], cols] * fade * 0.6
        # тротуар
        cv.ch[g] = CH("▁")
        cv.fg[g] = (0.35, 0.25, 0.4)
        cv.bg[g] = (0.06, 0.04, 0.08)
        # разметка
        my = g + max(2, sh // 3) + max(1, sh // 3)
        if g < my < H - 2:
            dash = ((np.arange(W) + int(self.cam * 4)) % 10) < 4
            cv.ch[my, dash] = CH("─")
            cv.fg[my, dash] = (0.35, 0.32, 0.2)
        # машины
        for ln in self.road:
            y, dr = ln["y"], ln["dir"]
            ln["xs"] += dr * ln["speed"] * dt
            ln["xs"][ln["xs"] > W + 30] -= W + 60
            ln["xs"][ln["xs"] < -30] += W + 60
            L = 7 if ln["scale"] >= 1 else 5
            for j, x in enumerate(ln["xs"].astype(int)):
                body = np.array(ln["col"][j % len(ln["col"])], np.float32)
                for i in range(L):
                    cx = x - dr * i
                    if 0 <= cx < W:
                        cv.ch[y, cx] = CH("█")
                        cv.fg[y, cx] = body
                    if 1 <= i <= L - 3 and 0 <= cx < W and y - 1 >= 0:
                        cv.ch[y - 1, cx] = CH("▄")
                        cv.fg[y - 1, cx] = body * 0.8
                front, rear = x, x - dr * (L - 1)
                if 0 <= front < W:
                    cv.fg[y, front] = (1.0, 0.95, 0.75)
                    E[y, front] += (2.0, 1.8, 1.3)
                if 0 <= rear < W:
                    cv.fg[y, rear] = (1.0, 0.1, 0.05)
                    E[y, rear] += (1.4, 0.08, 0.04)
                for i in range(1, 16):  # луч фар
                    bx = front + dr * i
                    if 0 <= bx < W:
                        E[y, bx] += np.array((0.6, 0.55, 0.4)) * (1 - i / 16) ** 2
                        if y + 1 < H:
                            E[y + 1, bx] += np.array((0.3, 0.27, 0.2)) * (1 - i / 16) ** 2

    def _rain(self, cv, B, t, dt, mx, my):
        W, H = self.W, self.H
        dr = self.drops
        n_act = int(len(dr["x"]) * self.rain_levels[self.rain_level] / self.rain_levels[-1])
        x, y, z, land = dr["x"][:n_act], dr["y"][:n_act], dr["z"][:n_act], dr["land"][:n_act]
        vy = 28 + 48 * z
        y += vy * dt
        x += self.wind * vy * dt * 2
        # энергетический зонт
        if self.mouse_seen:
            Rz = max(4.0, H * 0.13)
            ax, ay = (x - mx) * 0.5, y - my
            d = np.sqrt(ax * ax + ay * ay) + 1e-6
            ins = d < Rz
            s = Rz / d[ins]
            x[ins] = mx + ax[ins] * s * 2
            y[ins] = my + ay[ins] * s
        # приземление → брызги
        hit = y >= land
        if hit.any():
            sp = np.stack([x[hit], land[hit], np.zeros(hit.sum()), z[hit]], 1)
            self.splash = np.concatenate([self.splash, sp])[-3000:]
            m = hit.sum()
            y[hit] = self.rng.uniform(-8, 0, m)
            x[hit] = self.rng.uniform(-W * .3, W * 1.3, m)
        # рисуем капли
        xi, yi = x.astype(int), y.astype(int)
        ok = (xi >= 0) & (xi < W) & (yi >= 0) & (yi < H)
        xi, yi, zz = xi[ok], yi[ok], z[ok]
        slant = "|" if abs(self.wind) < 0.15 else ("/" if self.wind < 0 else "\\")
        chars = np.where(zz > 0.55, CH(slant), np.where(zz > 0.25, CH(":"), CH("'")))
        col = (np.array([0.45, 0.55, 0.8], np.float32) * (0.25 + 0.75 * zz)[:, None]) + B[yi, xi] * 1.8
        cv.ch[yi, xi] = chars
        cv.fg[yi, xi] = col
        # хвосты у ближних капель
        nr = (zz > 0.7) & (yi > 0)
        cv.ch[yi[nr] - 1, xi[nr]] = CH(slant)
        cv.fg[yi[nr] - 1, xi[nr]] = col[nr] * 0.5
        # брызги
        if len(self.splash):
            self.splash[:, 2] += dt
            self.splash = self.splash[self.splash[:, 2] < 0.18]
            sx, sy = self.splash[:, 0].astype(int), self.splash[:, 1].astype(int)
            ok = (sx >= 0) & (sx < W) & (sy >= 0) & (sy < H)
            age = self.splash[ok, 2]
            sx, sy = sx[ok], sy[ok]
            cv.ch[sy, sx] = np.where(age < 0.07, CH("o"), CH("."))
            cv.fg[sy, sx] = np.array([0.5, 0.6, 0.85], np.float32) * (0.4 + 0.6 * self.splash[ok, 3])[:, None] + B[sy, sx]
        # контур зонта
        if self.mouse_seen and self.rain_level:
            Rz = max(4.0, H * 0.13)
            a = np.linspace(-1.35, 1.35, int(Rz * 5))
            ux = (mx + np.sin(a) * Rz * 2).astype(int)
            uy = (my - np.cos(a) * Rz).astype(int)
            ok = (ux >= 0) & (ux < W) & (uy >= 0) & (uy < H)
            shimmer = 0.5 + 0.5 * np.sin(a * 9 - t * 6)
            ux, uy, shimmer = ux[ok], uy[ok], shimmer[ok]
            aa = a[ok]
            cv.ch[uy, ux] = np.where(np.abs(aa) < 0.45, CH("─"), np.where(aa < 0, CH("╱"), CH("╲")))
            lc = np.array(hsv(0.83 + 0.12 * math.sin(t * 0.7), 0.7, 1.0), np.float32)
            cv.fg[uy, ux] = lc * (0.25 + 0.5 * shimmer)[:, None]

    def _do_glitch(self, cv, t):
        rng = self.rng
        H, W = self.H, self.W
        for _ in range(int(H * 0.25)):
            y0 = int(rng.integers(0, H))
            h = int(rng.integers(1, 4))
            s = int(rng.integers(-W // 8, W // 8))
            sl = slice(y0, min(H, y0 + h))
            cv.ch[sl] = np.roll(cv.ch[sl], s, axis=1)
            cv.fg[sl] = np.roll(cv.fg[sl], s, axis=1)
            cv.bg[sl] = np.roll(cv.bg[sl], s, axis=1)
        cv.fg[..., 0] = np.roll(cv.fg[..., 0], 1, axis=1)
        cv.fg[..., 2] = np.roll(cv.fg[..., 2], -1, axis=1)
        cv.bg[..., 0] = np.roll(cv.bg[..., 0], 2, axis=1)
        noise = rng.random((H, W)) < 0.02
        cv.ch[noise] = rng.choice(CH.many("01#%&@$▓▒░<>/\\"), noise.sum())
        cv.fg[noise] = (0.2, 1.0, 0.8)


if __name__ == "__main__":
    run(City, "CYBERPUNK CITY — неон, дождь, мокрый асфальт",
        ["мышь — неоновый фонарь + зонт от дождя, параллакс",
         "клик — глитч     колесо — ветер",
         "r — сила дождя   p — панорама   space — пауза   q — выход"])
