#!/usr/bin/env python3
"""
dark_fantasy.py — проклятая долина: кровавая луна, замок на скале,
мёртвые деревья, кладбище, туман и трава, которая гнётся на ветру.

  Мышь:  курсор — фонарь: освещает долину, разгоняет туман, трава
         расступается, светлячки слетаются к свету.
  Клик:  удар молнии в точку курсора.   Колесо: сила ветра.
  m — цвет луны    r — дождь    space — пауза    q — выход
"""
import math

import numpy as np

from ascii_engine import CH, Canvas, bloom, fbm, mix, run, smoothstep

MOONS = [np.array([0.95, 0.28, 0.16], np.float32),   # кровавая
         np.array([0.88, 0.88, 0.78], np.float32),   # бледная
         np.array([0.45, 0.75, 1.00], np.float32)]   # ледяная


class Static:
    """Неподвижный слой: символы/цвета + маска непрозрачного фона и символов."""

    def __init__(self, W, H):
        self.solid = np.zeros((H, W), bool)
        self.glyph = np.zeros((H, W), bool)
        self.ch = np.zeros((H, W), np.int32)
        self.fg = np.zeros((H, W, 3), np.float32)
        self.bg = np.zeros((H, W, 3), np.float32)
        self.W, self.H = W, H

    def put(self, y, x, c, fg, solid_bg=None):
        if 0 <= y < self.H and 0 <= x < self.W:
            self.glyph[y, x] = c != " "
            self.ch[y, x] = CH(c)
            self.fg[y, x] = fg
            if solid_bg is not None:
                self.solid[y, x] = True
                self.bg[y, x] = solid_bg

    def compose(self, cv):
        cv.bg[:] = np.where(self.solid[..., None], self.bg, cv.bg)
        cv.ch[:] = np.where(self.glyph, self.ch, np.where(self.solid, 0, cv.ch))
        cv.fg[:] = np.where(self.glyph[..., None], self.fg, cv.fg)


def branch_char(ang):
    a = (math.degrees(ang) + 180) % 180  # 0 = вверх
    if a < 22 or a > 158:
        return "|"
    if a < 68:
        return "/"
    if a < 112:
        return "_"
    return "\\"


def draw_tree(S, rng, x, y, ang, length, thick, depth, col, solid_col):
    """Рекурсивное мёртвое дерево; толстые части — сплошной силуэт."""
    for _ in range(int(length)):
        ang += rng.normal(0, 0.12)
        ang = max(-1.15, min(1.15, ang))
        nx, ny = x + math.sin(ang) * 2.0, y - math.cos(ang)
        steps = max(1, int(max(abs(nx - x), abs(ny - y)) * 1.5))
        for s in range(steps):
            px = x + (nx - x) * s / steps
            py = y + (ny - y) * s / steps
            if thick >= 1.5:
                hw = int(thick)
                for dx in range(-hw, hw + 1):
                    S.put(int(py), int(px) + dx, " ", col, solid_col)
                S.put(int(py), int(px) - hw - 1, "(" if rng.random() < .5 else "|", col * 1.8)
                S.put(int(py), int(px) + hw + 1, ")" if rng.random() < .5 else "|", col * 2.5)
            else:
                S.put(int(py), int(px), branch_char(ang), col * (1.6 if thick > 0.7 else 1.2))
        x, y = nx, ny
    if depth <= 0 or length < 2:
        S.put(int(y), int(x), "'" if rng.random() < .5 else ",", col * 1.3)
        return
    n = 2 if rng.random() < 0.7 else 3
    for i in range(n):
        da = rng.uniform(0.35, 0.8) * (1 if i % 2 else -1) + rng.normal(0, 0.15)
        draw_tree(S, rng, x, y, ang + da, length * rng.uniform(0.55, 0.78),
                  thick * 0.6, depth - 1, col, solid_col)


class Valley:
    def __init__(self, W, H):
        self.W, self.H = W, H
        self.cv = Canvas(W, H)
        rng = self.rng = np.random.default_rng(666)
        self.Y, self.X = np.mgrid[0:H, 0:W].astype(np.float32)
        xs = np.arange(W, dtype=np.float32)

        # небо
        y = (np.arange(H, dtype=np.float32) / H)[:, None]
        top = np.array([0.005, 0.01, 0.03], np.float32)
        hor = np.array([0.09, 0.05, 0.11], np.float32)
        self.sky = np.broadcast_to((top + (hor - top) * y ** 1.4)[:, None, :], (H, W, 3)).copy()
        self.moon_i = 0
        self.mcx, self.mcy, self.mR = W * 0.70, H * 0.20, max(3.5, H * 0.115)
        d = np.sqrt(((self.X - self.mcx) * 0.5) ** 2 + (self.Y - self.mcy) ** 2)
        self.moon_d = d
        crater = fbm(self.X * 0.25, self.Y * 0.5, 4, seed=9.0)
        self.moon_tex = (0.55 + 0.6 * crater).astype(np.float32)
        # звёзды
        n = W * H // 55
        sx, sy = rng.integers(0, W, n), rng.integers(0, int(H * 0.6), n)
        keep = d[sy, sx] > self.mR * 1.6
        self.stars = np.stack([sy[keep], sx[keep]], 1)
        self.star_ph = rng.uniform(0, 50, keep.sum())
        self.star_b = rng.random(keep.sum()) ** 3

        # облака
        cy, cx = np.mgrid[0:H, 0:W * 2].astype(np.float32)
        tex = fbm(cx * 0.03, cy * 0.12, 5, seed=1.0)
        self.cloud_W = W * 2
        self.clouds = (smoothstep(0.5, 0.8, tex) * smoothstep(0.55, 0.1, cy / H)).astype(np.float32)

        # ─── дальний слой: горы + замок + холмы с деревьями + кладбище
        S = self.back = Static(W, H)
        n1 = fbm(xs * 0.025, np.full(W, 3.3), 5, seed=2.0)
        ridge = H * 0.60 - H * 0.22 * (n1 - 0.3) + H * 0.025 * np.abs(np.sin(xs * 0.19))
        cxp = int(W * 0.56)
        # скала-плато под замок с обрывистыми склонами
        half = len(self.CASTLE[0]) // 2 - 1
        plateau = min(H * 0.40, ridge[cxp] - H * 0.08)
        cone = plateau + np.maximum(np.abs(xs - cxp) - half, 0) * 0.55 + rng.normal(0, 0.4, W)
        ridge = np.minimum(ridge, cone)
        ridge[cxp - half:cxp + half + 1] = plateau
        ridge = ridge.astype(int)
        mcol = np.array([0.035, 0.03, 0.06], np.float32)
        for x in range(W):
            r = ridge[x]
            S.solid[r:, x] = True
            S.bg[r:, x] = mcol * (1 + 0.6 * (np.arange(r, H) - r)[:, None] / H)
            sl = ridge[min(x + 1, W - 1)] - ridge[max(x - 1, 0)]
            S.put(r, x, "_" if sl == 0 else ("/" if sl < 0 else "\\"), np.array([0.25, 0.12, 0.18]), S.bg[r, x])
            # каменная текстура; склоны к луне (справа) — светлее
            lit = 1.0 if sl >= 0 else 0.55
            for yy in range(r + 1, H):
                if rng.random() < 0.10:
                    S.put(yy, x, "'.,:^"[int(rng.integers(0, 5))], np.array([0.12, 0.06, 0.09]) * lit
                          * (1 - (yy - r) / H), S.bg[yy, x])
        self.castle_windows = []
        self._castle(S, cxp, ridge[cxp])

        hills = (H * 0.66 + H * 0.035 * np.sin(xs * 0.05) + H * 0.02 * np.sin(xs * 0.13 + 1)).astype(int)
        hcol = np.array([0.02, 0.025, 0.035], np.float32)
        for x in range(W):
            S.solid[hills[x]:, x] = True
            S.bg[hills[x]:, x] = hcol
            S.ch[hills[x]:, x] = 0
            S.glyph[hills[x]:, x] = False
            S.put(hills[x], x, "~" if x % 3 else "-", np.array([0.07, 0.09, 0.1]), hcol)
        tcol = np.array([0.03, 0.03, 0.045], np.float32)
        for tx in rng.choice(np.arange(4, W - 4), max(3, W // 18), replace=False):
            draw_tree(S, rng, float(tx), float(hills[tx]), rng.normal(0, 0.15),
                      rng.uniform(H * 0.04, H * 0.09), 0.9, 3, np.array([0.07, 0.05, 0.08], np.float32), tcol)
        self.hills = hills

        # ─── ближний слой: два огромных корявых дерева по краям + надгробья
        F = self.front = Static(W, H)
        bark = np.array([0.012, 0.01, 0.015], np.float32)
        rimc = np.array([0.20, 0.07, 0.10], np.float32)
        draw_tree(F, rng, W * 0.07, H - 1.0, 0.22, H * 0.26, max(2.0, W / 80), 6, rimc, bark)
        draw_tree(F, rng, W * 0.95, H - 1.0, -0.3, H * 0.20, max1(W / 100), 5, rimc, bark)
        self.graves = []
        gtop = int(H * 0.74)
        for gx in rng.choice(np.arange(int(W * .15), int(W * .88)), max(3, W // 22), replace=False):
            gy = int(gtop + rng.uniform(-1, 3))
            stone = np.array([0.16, 0.16, 0.2], np.float32) * rng.uniform(0.7, 1.2)
            if rng.random() < 0.5:  # крест
                for yy, row in enumerate([" | ", "-+-", " | ", " | "]):
                    for xx, c in enumerate(row):
                        if c != " ":
                            F.put(gy - 3 + yy, int(gx) - 1 + xx, c, stone)
            else:  # надгробие
                for yy, row in enumerate([".-.", "|R|", "| |"]):
                    for xx, c in enumerate(row):
                        cc = {"R": "+", ".": "▄", "-": "▀"}.get(c, c)
                        F.put(gy - 2 + yy, int(gx) - 1 + xx, cc, stone, stone * 0.35)
            self.graves.append((gx, gy))

        self.front_occ = F.solid | F.glyph
        # ─── трава
        self.gtop = gtop
        base = (gtop + H * 0.02 * np.sin(xs * 0.07) + rng.normal(0, 0.6, W)).astype(int)
        blade = np.where(rng.random(W) < 0.55, rng.integers(1, max(2, int(H * 0.07)), W), 0)
        self.gtip = base - blade  # верхушка травинки в каждой колонке
        self.gbase = base
        self.grass = (self.Y >= self.gtip[None, :]).astype(bool)
        self.depth = np.clip((self.Y - gtop) / max(1, H - gtop), 0, 1).astype(np.float32)
        self.jit = rng.normal(0, 0.28, (H, W)).astype(np.float32)
        self.gshade = rng.uniform(0.6, 1.15, (H, W)).astype(np.float32)
        self.flowers = (rng.random((H, W)) < 0.012) & self.grass & (self.Y > self.gbase[None, :])
        self.shrooms = (rng.random((H, W)) < 0.006) & self.grass & (self.Y > self.gbase[None, :] + 1)
        self.shroom_ph = rng.uniform(0, 6, (H, W)).astype(np.float32)

        # туман
        fy, fx = np.mgrid[0:H, 0:W * 2].astype(np.float32)
        self.fog_W = W * 2
        self.fog = fbm(fx * 0.045, fy * 0.22, 4, seed=5.0).astype(np.float32)
        self.fog_sp = rng.random((H, W * 2)).astype(np.float32)
        self.fog_band = (np.exp(-((np.arange(H) - H * 0.68) / (H * 0.09)) ** 2) * 0.9
                         + np.exp(-((np.arange(H) - H * 0.52) / (H * 0.05)) ** 2) * 0.4).astype(np.float32)

        # светлячки
        n = max(25, W * H // 160)
        self.fx = rng.uniform(0, W, n)
        self.fy = rng.uniform(H * 0.45, H * 0.95, n)
        self.fvx = np.zeros(n)
        self.fvy = np.zeros(n)
        self.fph = rng.uniform(0, 100, n)
        self.fkind = rng.random(n) < 0.15  # блуждающие огни (синие)

        # летучие мыши
        self.bats = [dict(x=rng.uniform(-W, W), y=rng.uniform(H * 0.1, H * 0.4), v=rng.uniform(8, 16),
                          ph=rng.uniform(0, 6)) for _ in range(5)]

        # дождь
        self.rain = False
        nr = W * H // 18
        self.rx, self.ry, self.rz = rng.uniform(0, W, nr), rng.uniform(0, H, nr), rng.random(nr)

        self.wind_k = 1.0
        self.bolts = []  # (клетки, возраст)
        self.flash = 0.0
        self.blast = None
        self.next_storm = 8.0
        self.mxs, self.mys = None, None

    CASTLE = [
        "                  !                  ",
        "                  ^                  ",
        "         !       /X\\       !         ",
        "         ^      /XXX\\      ^         ",
        "        /X\\    /XXXXX\\    /X\\        ",
        "       /XXX\\   |XXwXX|   /XXX\\       ",
        "       |XwX|   |XXXXX|   |XwX|       ",
        "   !   |XXX|  n|XXwXX|n  |XXX|   !   ",
        "   ^   |XXX|nnn|XXXXX|nnn|XwX|   ^   ",
        "  /X\\  |XwX|XXX|XXwXX|XXX|XXX|  /X\\  ",
        "  |w|nn|XXX|XwX|XXXXX|XwX|XXX|nn|w|  ",
        "  |X|XX|XXX|XXX|XX^XX|XXX|XwX|XX|X|  ",
        " n|X|XX|XXX|XXX|X|X|X|XXX|XXX|XX|X|n ",
        "XXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXX",
    ]

    def _castle(self, S, cx, base):
        dark = np.array([0.012, 0.008, 0.018], np.float32)
        edge = np.array([0.20, 0.07, 0.10], np.float32)
        art = self.CASTLE
        h = len(art)
        x0 = cx - len(art[0]) // 2
        for r, row in enumerate(art):
            y = base - h + 2 + r
            for c, ch in enumerate(row):
                x = x0 + c
                if ch == " ":
                    continue
                if ch == "X":
                    S.put(y, x, " ", dark, dark)
                elif ch == "w":
                    S.put(y, x, "▪", (1, .5, .1), dark)
                    self.castle_windows.append((y, x, self.rng.uniform(0, 50)))
                elif ch == "n":
                    S.put(y, x, "▄", dark * 4)
                elif ch == "!":
                    S.put(y, x, "|", edge * 0.7)
                else:
                    # грань, обращённая к луне (справа), светлее
                    k = 1.6 if (ch == "\\" or (ch == "|" and c > 0 and row[c - 1] == "X")) else 0.9
                    S.put(y, x, ch, edge * k, dark if ch != "^" else None)

    # ─────────────────────────────────────────────────────────────────────
    def frame(self, t, dt, inp):
        W, H, cv, rng = self.W, self.H, self.cv, self.rng
        for k in inp.keys:
            if k == "m":
                self.moon_i = (self.moon_i + 1) % len(MOONS)
            elif k == "r":
                self.rain = not self.rain
        self.wind_k = float(np.clip(self.wind_k + inp.wheel * 0.15, 0.1, 3.5))
        if inp.mx is not None:
            if self.mxs is None:
                self.mxs, self.mys = float(inp.mx), float(inp.my)
            a = min(1.0, dt * 10)
            self.mxs += (inp.mx - self.mxs) * a
            self.mys += (inp.my - self.mys) * a
        has_m = self.mxs is not None
        mx, my = (self.mxs, self.mys) if has_m else (-1e4, -1e4)
        for (x, y, b) in inp.clicks:
            self._strike(x, y)
        self.next_storm -= dt
        if self.next_storm < 0:  # далёкая гроза сама по себе
            self.next_storm = rng.uniform(10, 25)
            self.flash = max(self.flash, 0.35)

        moon = MOONS[self.moon_i]
        E = np.zeros((H, W, 3), np.float32)
        cv.ch[:] = 0
        cv.fg[:] = 0
        cv.bg[:] = self.sky

        # луна и гало
        d, R = self.moon_d, self.mR
        cv.bg += moon * (0.35 * np.exp(-np.maximum(d - R, 0) / (R * 1.1)))[..., None]
        cv.bg += moon * (0.08 * np.exp(-np.maximum(d - R, 0) / (R * 4)))[..., None]
        disc = d < R
        limb = np.sqrt(np.clip(1 - (d / R) ** 2, 0, 1))
        shade = (self.moon_tex * (0.55 + 0.45 * limb))[disc]
        cv.bg[disc] = moon * shade[:, None] * 0.85
        ramp = CH.many(" .:-=+*#")
        cv.ch[disc] = ramp[np.clip((shade * 5).astype(int), 0, 7)]
        cv.fg[disc] = moon * np.clip(shade * 1.15, 0, 1)[:, None]

        # звёзды
        sy, sx = self.stars[:, 0], self.stars[:, 1]
        tw = 0.5 + 0.5 * np.sin(t * (1 + self.star_b * 3) + self.star_ph)
        b = (0.15 + 0.85 * self.star_b) * (0.4 + 0.6 * tw)
        cv.ch[sy, sx] = np.where(b > 0.75, CH("+"), np.where(b > 0.4, CH("*"), CH(".")))
        cv.fg[sy, sx] = np.array([0.75, 0.78, 0.95], np.float32) * b[:, None]

        # облака, освещённые луной по краям
        ccols = (np.arange(W) + int(t * 1.2)) % self.cloud_W
        cd = self.clouds[:, ccols]
        rim = np.exp(-np.maximum(d - R, 0) / (R * 1.5))
        ccol = np.array([0.03, 0.025, 0.045], np.float32) + moon * 0.25 * rim[..., None]
        cv.bg[:] = mix(cv.bg, ccol, cd * 0.92)
        cv.ch[:] = np.where(cd > 0.45, 0, cv.ch)

        # летучие мыши
        for bt in self.bats:
            bt["x"] += bt["v"] * dt
            if bt["x"] > W + 10:
                bt["x"], bt["y"] = -rng.uniform(10, W), rng.uniform(H * 0.08, H * 0.4)
            bx = int(bt["x"])
            by = int(bt["y"] + 1.5 * math.sin(t * 2 + bt["ph"]))
            wing = "^v^" if math.sin(t * 18 + bt["ph"]) > 0 else "-v-"
            for i, c in enumerate(wing):
                if 0 <= bx + i < W and 0 <= by < H:
                    cv.ch[by, bx + i] = CH(c)
                    cv.fg[by, bx + i] = (0.12, 0.06, 0.12) if d[by, bx + i] > R else (0.02, 0.0, 0.02)

        # горы, замок, холмы
        self.back.compose(cv)
        for (yy, xx, ph) in self.castle_windows:
            fl = 0.65 + 0.35 * math.sin(t * 7 + ph) * math.sin(t * 3.1 + ph * 2)
            if math.sin(t * 0.2 + ph) < -0.9:
                fl *= 0.1
            cv.fg[yy, xx] = np.array([1.0, 0.45, 0.1]) * fl
            E[yy, xx] += np.array([1.0, 0.4, 0.08]) * fl * 0.9

        # туман (курсор его разгоняет)
        fcols = (np.arange(W) + int(t * 2.2)) % self.fog_W
        f = self.fog[:, fcols]
        fog = np.clip((f - 0.35) * 2.2, 0, 1) * self.fog_band[:, None]
        if has_m:
            dm = ((self.X - mx) * 0.5) ** 2 + (self.Y - my) ** 2
            fog *= 1 - np.exp(-dm / (H * 0.12) ** 2)
        fogc = np.array([0.10, 0.10, 0.14], np.float32) + moon * 0.06
        cv.bg[:] = mix(cv.bg, fogc, fog * 0.8)
        cv.fg[:] = mix(cv.fg, fogc, fog * 0.7)
        wisp = (fog > 0.3) & (cv.ch == 0) & (self.fog_sp[:, fcols] < fog * 0.35)
        cv.ch[wisp] = np.where(fog[wisp] > 0.55, CH("~"), CH("-"))
        cv.fg[wisp] = fogc * 1.6

        # передний план: деревья-великаны, надгробья
        self.front.compose(cv)

        # трава
        self._grass(cv, E, t, dt, mx, my, moon)

        # светлячки
        self._fireflies(cv, E, t, dt, mx, my, has_m)

        if self.rain:
            self._rain(cv, dt)

        # фонарь у курсора
        if has_m:
            fl = 0.9 + 0.1 * math.sin(t * 17) * math.sin(t * 7.7)
            dm = ((self.X - mx) * 0.5) ** 2 + (self.Y - my) ** 2
            Lm = (np.exp(-dm / (H * 0.2) ** 2) * fl)[..., None]
            warm = np.array([1.0, 0.62, 0.28], np.float32)
            cv.fg += (cv.fg * 2.2 + warm * 0.35) * Lm * (cv.ch != 0)[..., None]
            cv.bg += warm * Lm * 0.12 + cv.bg * Lm * 1.5
            iy, ix = int(np.clip(my, 0, H - 1)), int(np.clip(mx, 0, W - 1))
            cv.ch[iy, ix] = CH("✦")
            cv.fg[iy, ix] = (1.0, 0.9, 0.6)
            E[iy, ix] += warm * 2.5

        # молнии
        self._lightning(cv, E, dt)

        B = bloom(E, max(2, W // 70), max(1, H // 45))
        cv.bg += B * 0.8
        cv.fg += B * 0.5
        if self.flash > 0:
            fc = np.array([0.55, 0.55, 0.8], np.float32) * self.flash
            cv.bg += fc * 0.5
            cv.fg += fc * 0.8 * (cv.ch != 0)[..., None]
            self.flash = max(0.0, self.flash - dt * 2.2)
        return cv

    # ─────────────────────────────────────────────────────────────────────
    def _grass(self, cv, E, t, dt, mx, my, moon):
        X, Y = self.X, self.Y
        wk = self.wind_k
        gust = 0.6 + 0.4 * math.sin(t * 0.37) * math.sin(t * 0.11 + 1)
        wind = (0.55 * np.sin(X * 0.09 - t * 2.1 * wk) + 0.35 * np.sin(X * 0.031 - t * 0.9 * wk + 1.3)) * gust * wk
        # травинки выше гнутся сильнее (кончики)
        hfac = 1.0 + 0.9 * np.clip((self.gbase[None, :] - Y) / 4, 0, 1)
        bend = wind * (0.35 + 0.7 * self.depth) * hfac + self.jit
        dx = X - mx
        dist2 = (dx * 0.5) ** 2 + (Y - my) ** 2
        R = self.H * 0.14
        bend += np.tanh(dx / 3) * np.exp(-dist2 / R ** 2) * 1.5
        if self.blast is not None:
            bx, by, age = self.blast
            ddx = X - bx
            dd = (ddx * 0.5) ** 2 + (Y - by) ** 2
            ring = np.exp(-((np.sqrt(dd) - age * 60) / 4) ** 2) * max(0, 1 - age * 1.5)
            bend += np.sign(ddx) * ring * 3
            self.blast = (bx, by, age + dt) if age < 0.8 else None

        g = self.grass & ~self.front_occ
        tip = (Y == self.gtip[None, :]) | (Y < self.gbase[None, :])
        ch = np.select(
            [np.abs(bend) > 1.75, bend < -0.45, bend > 0.45, tip, self.jit > 0.2, self.jit < -0.25],
            [CH("_"), CH("\\"), CH("/"), CH("|"), CH("'"), CH(",")],
            default=CH("|"))
        base_c = np.array([0.02, 0.09, 0.05], np.float32)
        tip_c = np.array([0.08, 0.26, 0.12], np.float32) + moon * 0.10
        k = np.clip((self.gbase[None, :] + 3 - Y) / 5, 0, 1)
        col = mix(base_c, tip_c, k) * self.gshade[..., None]
        col *= (1.0 - 0.6 * self.depth)[..., None]  # передний план темнее — силуэт
        cv.ch[g] = ch[g]
        cv.fg[g] = col[g]
        under = g & (Y > self.gbase[None, :])
        cv.bg[under] = np.array([0.01, 0.02, 0.015], np.float32) * (1 + self.depth[under, None])
        # цветы и грибы-светляки
        fl = self.flowers
        cv.ch[fl] = CH("*")
        cv.fg[fl] = (0.55, 0.05, 0.15)
        sh = self.shrooms
        pulse = 0.5 + 0.5 * np.sin(t * 1.5 + self.shroom_ph[sh])
        cv.ch[sh] = CH("o")
        cv.fg[sh] = np.array([0.2, 0.8, 0.9], np.float32) * (0.4 + 0.6 * pulse)[:, None]
        E[sh] += np.array([0.1, 0.45, 0.55], np.float32) * pulse[:, None]

    def _fireflies(self, cv, E, t, dt, mx, my, has_m):
        W, H = self.W, self.H
        x, y, ph = self.fx, self.fy, self.fph
        ax = np.sin(t * 0.7 + ph) * 6 + np.sin(t * 1.9 + ph * 3) * 3
        ay = np.cos(t * 0.6 + ph * 1.7) * 3 + np.sin(t * 2.3 + ph) * 1.5
        if has_m:
            dx, dy = mx - x, my - y
            d = np.sqrt((dx * 0.5) ** 2 + dy * dy) + 1e-3
            near = d < H * 0.45
            # кружат вокруг фонаря
            orb = H * 0.06 + (ph % 1) * H * 0.08
            pull = np.where(near, (d - orb) / d * 9, 0)
            ax += dx * pull * 0.5 - dy * near * 3 / d * 6
            ay += dy * pull + dx * near * 0.5 / d * 4
        self.fvx = self.fvx * (1 - dt * 1.8) + ax * dt
        self.fvy = self.fvy * (1 - dt * 1.8) + ay * dt
        x += self.fvx * dt * 3
        y += self.fvy * dt * 3
        np.clip(y, H * 0.3, H - 1, out=y)
        x[x < 0] += W
        x[x >= W] -= W
        blink = np.clip(np.sin(t * 2.5 + ph * 7) * 1.5 + 0.6, 0, 1)
        xi, yi = x.astype(int) % W, y.astype(int)
        on = blink > 0.05
        wisp = self.fkind
        col = np.where(wisp[:, None], np.array([0.4, 0.7, 1.0]), np.array([0.85, 1.0, 0.35])) * blink[:, None]
        cv.ch[yi[on], xi[on]] = np.where(blink[on] > 0.6, np.where(wisp[on], CH("o"), CH("•")), CH("·"))
        cv.fg[yi[on], xi[on]] = np.clip(col[on] * 1.2, 0, 1)
        np.add.at(E, (yi[on], xi[on]), col[on] * 1.4)

    def _rain(self, cv, dt):
        W, H = self.W, self.H
        vy = 30 + 40 * self.rz
        self.ry += vy * dt
        self.rx += -0.3 * self.wind_k * vy * dt
        out = self.ry >= H
        self.ry[out] -= H
        self.rx %= W
        xi, yi = self.rx.astype(int) % W, self.ry.astype(int)
        cv.ch[yi, xi] = np.where(self.rz > 0.6, CH("/"), CH("'"))
        cv.fg[yi, xi] = np.array([0.35, 0.4, 0.55], np.float32) * (0.4 + 0.6 * self.rz)[:, None]

    def _strike(self, tx, ty):
        rng, W = self.rng, self.W
        cells = []
        x = tx + rng.integers(-W // 6, W // 6)
        for y in range(0, ty + 1):
            remaining = ty - y + 1
            drift = (tx - x) / remaining
            step = int(np.clip(round(drift + rng.normal(0, 1.1)), -2, 2))
            c = "|" if step == 0 else ("\\" if step > 0 else "/")
            cells.append((y, x, c, 1.0))
            x += step
            if rng.random() < 0.08 and y < ty - 3:  # ответвление
                bx, sgn = x, rng.choice([-1, 1])
                for by in range(y + 1, min(ty, y + int(rng.integers(3, 9)))):
                    bx += sgn * int(rng.integers(0, 3))
                    cells.append((by, bx, "\\" if sgn > 0 else "/", 0.6))
        cells.append((ty, tx, "*", 1.0))
        self.bolts.append([cells, 0.0])
        self.flash = 1.0
        self.blast = (tx, ty, 0.0)

    def _lightning(self, cv, E, dt):
        W, H = self.W, self.H
        alive = []
        for b in self.bolts:
            cells, age = b
            b[1] += dt
            if age > 0.55:
                continue
            alive.append(b)
            vis = (age < 0.08) or (0.14 < age < 0.22) or (0.3 < age < 0.55)
            if not vis:
                continue
            k = 1.0 if age < 0.3 else (0.55 - age) / 0.25
            for (y, x, c, w) in cells:
                if 0 <= x < W and 0 <= y < H:
                    cv.ch[y, x] = CH(c)
                    cv.fg[y, x] = np.array([0.9, 0.85, 1.0]) * k * (0.6 + 0.4 * w)
                    E[y, x] += np.array([0.7, 0.6, 1.2]) * k * w * 1.5
        self.bolts = alive


def max1(v):
    return max(1.6, v)


if __name__ == "__main__":
    run(Valley, "DARK FANTASY — проклятая долина",
        ["мышь — фонарь: свет, туман рассеивается, трава расступается,",
         "        светлячки летят к огню",
         "клик — удар молнии      колесо — сила ветра",
         "m — луна (кровавая/бледная/ледяная)   r — дождь   q — выход"])
