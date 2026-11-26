//! Пиксель-арт персонажи. Каждый собирается из частей (ноги, корпус,
//! голова, плащ, руки, оружие) на маленьком холсте и анимируется
//! параметрически: шаг, удар, заклинание, полёт от молнии, падение.
//! Потом холст обводится тёмным контуром, как в классическом пиксель-арте,
//! и переносится на пиксельный слой с освещением.
//!
//! Координаты частей: x вправо, y вниз, (0, 0) — между ступнями (у дракона —
//! центр тела); персонаж смотрит вправо, влево он отражается целиком.

use std::f32::consts::{FRAC_PI_2, PI};

use crate::color::{rgb, Rgb};
use crate::grid::Pixels;

#[derive(Clone, Copy, Default)]
pub struct Look {
    pub metal: Rgb,
    pub cape: Rgb,
    pub shield: Rgb,
    pub robe: Rgb,
    pub glow: Rgb,
    pub bone: Rgb,
    pub eye: Rgb,
}

/// Состояние анимации на этот кадр.
#[derive(Clone, Copy, Default)]
pub struct Anim {
    /// фаза шага (радианы, растёт с пройденным путём)
    pub walk: f32,
    pub moving: bool,
    /// прогресс удара 0..1 (None — не бьёт)
    pub attack: Option<f32>,
    /// прогресс заклинания 0..1
    pub cast: Option<f32>,
    pub airborne: bool,
    pub t: f32,
    pub wind: f32,
    pub seed: f32,
}

const OUTLINE: Rgb = rgb(0.02, 0.015, 0.03);

/// Маленький холст для одного персонажа.
pub struct Spr {
    w: i32,
    h: i32,
    ox: f32,
    oy: f32,
    flip: bool,
    tilt: f32,
    pivot: (f32, f32),
    col: Vec<Rgb>,
    on: Vec<bool>,
    glows: Vec<(f32, f32, f32, Rgb)>,
}

impl Spr {
    pub fn new(w: i32, h: i32, ox: f32, oy: f32, flip: bool) -> Spr {
        let n = (w * h) as usize;
        Spr { w, h, ox, oy, flip, tilt: 0.0, pivot: (0.0, 0.0), col: vec![Rgb::BLACK; n], on: vec![false; n], glows: Vec::new() }
    }

    /// Пиксель холста (для экспорта в Aseprite).
    pub fn pixel(&self, x: i32, y: i32) -> Option<Rgb> {
        let i = (y * self.w + x) as usize;
        self.on[i].then(|| self.col[i])
    }

    /// Поворот всего персонажа вокруг точки (в его координатах).
    pub fn set_tilt(&mut self, tilt: f32, pivot: (f32, f32)) {
        self.tilt = tilt;
        self.pivot = pivot;
    }

    fn tf(&self, x: f32, y: f32) -> (f32, f32) {
        let x = if self.flip { -x } else { x };
        let px = if self.flip { -self.pivot.0 } else { self.pivot.0 };
        let tilt = if self.flip { -self.tilt } else { self.tilt };
        let (dx, dy) = (x - px, y - self.pivot.1);
        let (s, c) = tilt.sin_cos();
        (px + dx * c - dy * s + self.ox, self.pivot.1 + dx * s + dy * c + self.oy)
    }

    fn set(&mut self, x: i32, y: i32, c: Rgb) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            let i = (y * self.w + x) as usize;
            self.col[i] = c;
            self.on[i] = true;
        }
    }

    /// Один пиксель (x, y — номер пикселя в координатах персонажа).
    pub fn px(&mut self, x: f32, y: f32, c: Rgb) {
        let (tx, ty) = self.tf(x + 0.5, y + 0.5);
        self.set(tx.floor() as i32, ty.floor() as i32, c);
    }

    /// Линия толщиной w пикселей.
    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, w: f32, c: Rgb) {
        let n = (((x1 - x0).abs().max((y1 - y0).abs())) * 2.0).ceil().max(1.0) as i32;
        let wi = w.max(1.0).round() as i32;
        let off = (wi - 1) as f32 * 0.5;
        for k in 0..=n {
            let t = k as f32 / n as f32;
            let (x, y) = (x0 + (x1 - x0) * t, y0 + (y1 - y0) * t);
            for a in 0..wi {
                for b in 0..wi {
                    self.px((x + a as f32 - off).round(), (y + b as f32 - off).round(), c);
                }
            }
        }
    }

    /// Залитый многоугольник (вершины — по краям пикселей).
    pub fn poly(&mut self, pts: &[(f32, f32)], c: Rgb) {
        let tp: Vec<(f32, f32)> = pts.iter().map(|&(x, y)| self.tf(x, y)).collect();
        let ymin = tp.iter().map(|p| p.1).fold(f32::MAX, f32::min).floor() as i32;
        let ymax = tp.iter().map(|p| p.1).fold(f32::MIN, f32::max).ceil() as i32;
        for y in ymin..ymax {
            let yc = y as f32 + 0.5;
            let mut xs = Vec::new();
            for k in 0..tp.len() {
                let (a, b) = (tp[k], tp[(k + 1) % tp.len()]);
                if (a.1 <= yc && b.1 > yc) || (b.1 <= yc && a.1 > yc) {
                    xs.push(a.0 + (yc - a.1) / (b.1 - a.1) * (b.0 - a.0));
                }
            }
            xs.sort_by(|a, b| a.total_cmp(b));
            for pair in xs.chunks(2) {
                if let [x0, x1] = pair {
                    let (s, e) = ((x0 - 0.5).ceil() as i32, (x1 - 0.5).floor() as i32);
                    for x in s..=e {
                        self.set(x, y, c);
                    }
                }
            }
        }
    }

    /// Прямоугольник из пикселей x0..=x1, y0..=y1.
    pub fn rect(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, c: Rgb) {
        self.poly(&[(x0, y0), (x1 + 1.0, y0), (x1 + 1.0, y1 + 1.0), (x0, y1 + 1.0)], c);
    }

    /// Эллипс.
    pub fn ellipse(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, c: Rgb) {
        let pts: Vec<(f32, f32)> = (0..16)
            .map(|k| {
                let a = k as f32 / 16.0 * 2.0 * PI;
                (cx + a.cos() * rx, cy + a.sin() * ry)
            })
            .collect();
        self.poly(&pts, c);
    }

    /// Свечение (рисуется на пиксельном слое поверх, аддитивно).
    pub fn glow(&mut self, x: f32, y: f32, r: f32, c: Rgb) {
        let (tx, ty) = self.tf(x + 0.5, y + 0.5);
        self.glows.push((tx, ty, r, c));
    }

    /// Тёмный контур по краю силуэта.
    pub fn outline(&mut self) {
        let mut add = Vec::new();
        for y in 0..self.h {
            for x in 0..self.w {
                if self.on[(y * self.w + x) as usize] {
                    continue;
                }
                let nb = [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)];
                if nb.iter().any(|&(a, b)| a >= 0 && b >= 0 && a < self.w && b < self.h && self.on[(b * self.w + a) as usize]) {
                    add.push((x, y));
                }
            }
        }
        for (x, y) in add {
            self.set(x, y, OUTLINE);
        }
    }

    /// Перенести на пиксельный слой: (fx, fy) — куда попадает точка (0, 0)
    /// персонажа. light — освещённость, tint — добавка (вспышка, ранение),
    /// alpha — прозрачность (истлевание), additive — призрачное свечение.
    #[allow(clippy::too_many_arguments)]
    pub fn blit(&self, pix: &mut Pixels, fx: i32, fy: i32, light: f32, tint: Rgb, alpha: f32, additive: bool) {
        let (bx, by) = (fx - self.ox as i32, fy - self.oy as i32);
        for y in 0..self.h {
            for x in 0..self.w {
                let i = (y * self.w + x) as usize;
                if !self.on[i] {
                    continue;
                }
                let c = self.col[i] * light + tint;
                if additive {
                    pix.add(bx + x, by + y, c * alpha);
                } else {
                    pix.over(bx + x, by + y, c, alpha);
                }
            }
        }
        for &(x, y, r, c) in &self.glows {
            pix.glow(bx as f32 + x, by as f32 + y, r, c * alpha);
        }
    }
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

/// Угол меча (от +x, вниз положительно) по прогрессу удара.
fn swing(p: f32) -> (f32, f32) {
    // (угол клинка, вынос руки вперёд)
    if p < 0.3 {
        (lerp(-1.2, -2.6, p / 0.3), 0.0)
    } else if p < 0.62 {
        (lerp(-2.6, 0.45, (p - 0.3) / 0.32), 1.0)
    } else {
        (lerp(0.45, -1.2, (p - 0.62) / 0.38), lerp(1.0, 0.0, (p - 0.62) / 0.38))
    }
}

fn legs(s: &mut Spr, a: &Anim, len: f32, w: f32, front: Rgb, back: Rgb, boot: Rgb) {
    let sw = if a.moving { a.walk.sin() } else { 0.0 };
    let air = if a.airborne { 0.6 } else { 0.0 };
    for (k, c) in [(-1.0f32, back), (1.0, front)] {
        let ang = sw * 0.55 * k + air * k;
        let (hx, hy) = (0.0, -len);
        let fx = ang.sin() * len;
        let fy = -len + ang.cos() * len;
        let kx = (hx + fx) * 0.5 + if a.moving { 0.6 } else { 0.0 };
        let ky = (hy + fy) * 0.5;
        s.line(hx, hy, kx, ky, w, c);
        s.line(kx, ky, fx, fy, w, c);
        s.line(fx, fy - 0.0, fx + 1.0, fy, 1.0, boot);
    }
}

fn sword(s: &mut Spr, hand: (f32, f32), ang: f32, len: f32, blade: Rgb, hilt: Rgb, glint: bool) {
    let (c, si) = (ang.cos(), ang.sin());
    let tip = (hand.0 + c * len, hand.1 + si * len);
    s.line(hand.0, hand.1, tip.0, tip.1, 1.0, blade);
    // гарда поперёк клинка
    s.line(hand.0 - si * 1.2, hand.1 + c * 1.2, hand.0 + si * 1.2, hand.1 - c * 1.2, 1.0, hilt);
    if glint {
        s.glow(tip.0, tip.1, 2.5, rgb(0.8, 0.85, 1.0) * 0.6);
    }
}

// ─────────────────────────────── персонажи ───────────────────────────────

pub fn knight(s: &mut Spr, l: &Look, a: &Anim) {
    let m = l.metal;
    let (ml, md) = (m * 1.35 + Rgb::splat(0.05), m * 0.6);
    let flutter = 1.0 + 0.7 * (a.t * 5.0 + a.seed).sin() + if a.moving { 1.0 } else { 0.0 } + a.wind.abs() * 0.5;
    // плащ за спиной
    s.poly(&[(-2.0, -11.0), (0.0, -11.0), (-1.0 - flutter * 0.6, -2.0), (-3.0 - flutter * 1.3, -1.0)], l.cape * 0.75);
    s.poly(&[(-2.0, -11.0), (-1.0, -11.0), (-2.0 - flutter, -2.0), (-3.0 - flutter * 1.3, -1.0)], l.cape);
    legs(s, a, 6.0, 2.0, md * 1.2, md * 0.8, rgb(0.12, 0.09, 0.07));
    // корпус
    s.rect(-2.0, -11.0, 1.0, -6.0, m);
    s.line(1.0, -11.0, 1.0, -7.0, 1.0, ml);
    s.line(-2.0, -6.0, 1.0, -6.0, 1.0, rgb(0.28, 0.2, 0.12));
    // шлем
    s.rect(-2.0, -15.0, 1.0, -12.0, m);
    s.line(-1.0, -15.0, 0.0, -15.0, 1.0, ml);
    s.px(0.0, -13.0, OUTLINE);
    s.px(1.0, -13.0, OUTLINE);
    s.px(-2.0, -16.0, l.cape);
    s.px(-3.0, -16.0, l.cape * 0.8);
    s.px(-4.0, -15.0, l.cape * 0.7);
    // меч
    let (ang, reach) = match a.attack {
        Some(p) => swing(p),
        None => (-1.25, 0.0),
    };
    let shoulder = (0.0, -10.0);
    let hand = (2.0 + reach * 1.5, -8.5 - reach * 0.5);
    s.line(shoulder.0, shoulder.1, hand.0, hand.1, 1.0, md);
    let striking = matches!(a.attack, Some(p) if (0.35..0.6).contains(&p));
    sword(s, hand, ang, 6.0, rgb(0.82, 0.85, 0.92), rgb(0.7, 0.55, 0.2), striking);
    // щит
    s.rect(1.0, -10.0, 2.0, -7.0, l.shield);
    s.px(2.0, -9.0, l.shield * 1.6 + Rgb::splat(0.1));
    s.line(1.0, -10.0, 1.0, -7.0, 1.0, l.shield * 0.7);
}

pub fn mage(s: &mut Spr, l: &Look, a: &Anim, necro: bool) {
    let sway = if a.moving { a.walk.sin() * 0.8 } else { 0.0 };
    let (r, rd) = (l.robe, l.robe * 0.6);
    // мантия: тёмная задняя половина, светлая передняя
    s.poly(&[(-2.0, -12.0), (1.0, -12.0), (3.0 + sway, 0.0), (-4.0 + sway, 0.0)], r);
    s.poly(&[(-2.0, -12.0), (-1.0, -12.0), (-1.5 + sway, 0.0), (-4.0 + sway, 0.0)], rd);
    s.line(-4.0 + sway, -0.0, 2.0 + sway, 0.0, 1.0, rd * 0.8);
    let foot = if a.moving && a.walk.sin() > 0.0 { 2.0 } else { -2.0 };
    if a.moving {
        s.px(foot + sway, 0.0, rgb(0.1, 0.08, 0.07));
    }
    // голова
    if necro {
        s.poly(&[(-2.0, -16.0), (1.0, -16.0), (2.0, -12.0), (-3.0, -11.0)], rd);
        s.rect(0.0, -14.0, 1.0, -13.0, rgb(0.03, 0.02, 0.04));
        s.px(1.0, -14.0, l.glow);
        s.glow(1.0, -14.0, 2.0, l.glow * 0.4);
    } else {
        s.rect(-1.0, -13.0, 1.0, -12.0, rgb(0.62, 0.48, 0.4));
        s.line(0.0, -11.0, 1.0, -10.0, 1.0, rgb(0.78, 0.78, 0.82));
        s.line(-3.0, -14.0, 2.0, -14.0, 1.0, rd);
        s.poly(&[(-2.0, -14.0), (1.0, -14.0), (-1.0, -17.0), (-3.5, -19.0)], r);
    }
    // посох
    let hand = (2.0, -8.0);
    let k = match a.cast {
        Some(p) => (p * PI).sin(),
        None => 0.0,
    };
    let ang = -FRAC_PI_2 + 0.65 * k; // наклон посоха вперёд при заклинании
    let (c, si) = (ang.cos(), ang.sin());
    let top = (hand.0 + 1.0 + c * 9.0, hand.1 + si * 9.0);
    let bot = (hand.0 + 1.0 - c * 8.0, hand.1 - si * 8.0);
    s.line(0.0, -10.0, hand.0, hand.1, 1.0, r * 0.85);
    s.line(bot.0, bot.1, top.0, top.1, 1.0, rgb(0.32, 0.22, 0.13));
    if necro {
        s.rect(top.0 - 1.0, top.1 - 2.0, top.0, top.1 - 1.0, l.bone);
    }
    let pulse = 0.75 + 0.25 * (a.t * 4.0 + a.seed).sin();
    if k > 0.2 {
        // вспышка заклинания — крестик вокруг навершия
        for (dx, dy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
            s.px(top.0 + dx, top.1 - 1.0 + dy, l.glow * (0.6 * k));
        }
        if k > 0.7 {
            for (dx, dy) in [(-2.0, 0.0), (2.0, 0.0), (0.0, -2.0)] {
                s.px(top.0 + dx, top.1 - 1.0 + dy, l.glow * 0.35);
            }
        }
    }
    s.px(top.0, top.1 - 1.0, l.glow * 1.2 + Rgb::splat(0.2));
    s.glow(top.0, top.1 - 1.0, 3.0 + 4.0 * k, l.glow * (0.45 * pulse + 0.5 * k));
}

pub fn skeleton(s: &mut Spr, l: &Look, a: &Anim) {
    let b = l.bone;
    let bd = b * 0.6;
    let rattle = ((a.t * 13.0 + a.seed).sin() * 0.6).round();
    legs(s, a, 6.0, 1.0, b, bd, bd);
    s.line(-1.0, -6.0, 1.0, -6.0, 1.0, b);
    s.line(0.0, -12.0, 0.0, -7.0, 1.0, bd);
    s.line(-1.0, -11.0, 1.0, -11.0, 1.0, b);
    s.line(-1.0, -9.0, 1.0, -9.0, 1.0, b);
    // череп
    s.rect(-1.0, -15.0 + rattle * 0.0, 1.0, -13.0, b);
    s.px(1.0, -14.0, l.eye);
    s.px(0.0, -12.0, bd);
    s.glow(1.0, -14.0, 2.0, l.eye * 0.5);
    // руки и ржавый меч
    let (ang, reach) = match a.attack {
        Some(p) => swing(p),
        None => (-0.9 + rattle * 0.05, 0.0),
    };
    let hand = (2.0 + reach, -8.0 - reach * 0.5);
    s.line(0.0, -11.0, -1.0 - if a.moving { a.walk.sin() } else { 0.0 }, -7.0, 1.0, bd);
    s.line(0.0, -11.0, hand.0, hand.1, 1.0, b);
    sword(s, hand, ang, 5.0, l.metal, rgb(0.3, 0.22, 0.15), false);
}

pub fn villager(s: &mut Spr, l: &Look, a: &Anim) {
    let r = l.robe;
    legs(s, a, 4.0, 1.0, r * 0.5, r * 0.4, rgb(0.08, 0.06, 0.05));
    s.poly(&[(-2.0, -12.0), (1.0, -12.0), (2.0, -3.0), (-3.0, -3.0)], r);
    s.poly(&[(-2.0, -12.0), (-1.0, -12.0), (-1.0, -3.0), (-3.0, -3.0)], r * 0.7);
    s.rect(-2.0, -15.0, 1.0, -12.0, r * 0.8);
    s.px(1.0, -13.0, rgb(0.6, 0.45, 0.36));
    // шест с фонарём, фонарь качается
    let sw = if a.moving { a.walk.sin() * 0.2 } else { 0.0 };
    let phi = (a.t * 3.0 + a.seed).sin() * 0.3 + sw + a.wind * 0.1;
    s.line(0.0, -10.0, 3.0, -9.0, 1.0, r * 0.9);
    s.line(3.0, -9.0, 5.0, -12.0, 1.0, rgb(0.3, 0.2, 0.12));
    let (lx, ly) = (5.0 + phi.sin() * 2.5, -12.0 + phi.cos() * 2.5);
    s.line(5.0, -12.0, lx, ly - 1.0, 1.0, rgb(0.2, 0.15, 0.1));
    let fl = 0.85 + 0.15 * (a.t * 11.0 + a.seed).sin();
    s.rect(lx - 0.5, ly - 1.0, lx + 0.5, ly, l.glow * fl);
    s.glow(lx, ly - 0.5, 7.0, l.glow * (0.35 * fl));
}

/// Призрачный олень — рисуется аддитивно, светится.
pub fn stag(s: &mut Spr, l: &Look, a: &Anim) {
    let c = l.glow;
    let sw = if a.moving { a.walk.sin() } else { 0.0 };
    for (k, x0) in [(1.0f32, -4.0f32), (-1.0, -3.0), (-1.0, 3.0), (1.0, 4.0)] {
        let fx = x0 + sw * 1.5 * k;
        s.line(x0, -5.0, (x0 + fx) * 0.5 + 0.5, -2.5, 1.0, c * 0.8);
        s.line((x0 + fx) * 0.5 + 0.5, -2.5, fx, 0.0, 1.0, c * 0.8);
    }
    s.ellipse(0.0, -7.0, 5.5, 2.4, c);
    s.line(4.0, -8.0, 6.0, -11.0, 2.0, c);
    s.rect(6.0, -12.0, 8.0, -11.0, c);
    s.px(9.0, -11.0, c * 0.9);
    s.px(-6.0, -8.0, c);
    // рога
    s.line(6.0, -12.0, 5.0, -16.0, 1.0, c);
    s.line(5.0, -16.0, 3.0, -18.0, 1.0, c);
    s.line(5.0, -14.0, 3.0, -15.0, 1.0, c);
    s.line(7.0, -12.0, 8.0, -16.0, 1.0, c);
    s.line(8.0, -16.0, 10.0, -18.0, 1.0, c);
    s.line(8.0, -14.0, 10.0, -15.0, 1.0, c);
    s.glow(0.0, -8.0, 9.0, c * 0.12);
}

/// Падение мёртвого: поворот на спину вокруг ступней.
pub fn fall_tilt(dead: f32) -> f32 {
    let p = (dead / 0.55).clamp(0.0, 1.0);
    -FRAC_PI_2 * (1.0 - (1.0 - p) * (1.0 - p))
}

/// Скелет рассыпается в кучку костей.
pub fn bones(s: &mut Spr, l: &Look, seed: f32) {
    let b = l.bone;
    s.rect(1.0 + (seed * 3.0).sin(), -2.0, 3.0 + (seed * 3.0).sin(), -1.0, b);
    s.line(-4.0, -1.0, -1.0, 0.0, 1.0, b * 0.8);
    s.line(-2.0, 0.0, 1.0, -1.0, 1.0, b * 0.7);
    s.line(3.0, 0.0, 6.0, 0.0, 1.0, b * 0.8);
    s.px(-5.0, 0.0, b * 0.6);
}

// ─────────────────────────────────── дракон ──────────────────────────────

pub fn dragon(s: &mut Spr, a: &Anim, moon: Rgb, breathing: bool) {
    let dark = rgb(0.06, 0.025, 0.05) + moon * 0.05;
    let mem = rgb(0.10, 0.035, 0.07) + moon * 0.08;
    let bone_c = rgb(0.16, 0.06, 0.09) + moon * 0.12;
    let f = (a.t * 4.5).sin(); // взмах: 1 — крылья вверху
    let wing = |s: &mut Spr, dx: f32, k: f32, c: Rgb, b: Rgb| {
        let front = (6.0 + dx, -2.0 - 16.0 * f * k);
        let back = (-12.0 + dx, -10.0 * f * k + 2.0);
        let mid = (-3.0 + dx, -9.0 * f * k);
        s.poly(&[(4.0 + dx, -2.0), front, mid, back, (-4.0 + dx, -1.0)], c);
        s.line(3.0 + dx, -2.0, front.0, front.1, 1.0, b);
        s.line(3.0 + dx, -2.0, back.0, back.1, 1.0, b);
        s.line(3.0 + dx, -2.0, mid.0, mid.1, 1.0, b);
    };
    wing(s, 3.0, 0.8, mem * 0.6, bone_c * 0.6);
    // хвост волной
    let mut prev = (-7.0, 0.0);
    for k in 1..16 {
        let x = -7.0 - k as f32 * 1.6;
        let y = (a.t * 3.0 - k as f32 * 0.5).sin() * 0.25 * k as f32;
        s.line(prev.0, prev.1, x, y, if k < 6 { 2.0 } else { 1.0 }, dark);
        prev = (x, y);
    }
    s.poly(&[(prev.0, prev.1 - 1.5), (prev.0 - 3.0, prev.1), (prev.0, prev.1 + 1.5)], dark);
    s.ellipse(0.0, 0.0, 8.0, 3.2, dark);
    s.line(-6.0, -3.0, 6.0, -3.0, 1.0, bone_c);
    s.line(-3.0, 3.0, -4.0, 5.0, 1.0, dark);
    s.line(3.0, 3.0, 2.0, 5.0, 1.0, dark);
    // шея и голова
    s.line(6.0, -1.0, 11.0, -4.0, 2.0, dark);
    s.poly(&[(11.0, -6.5), (16.0, -5.0), (17.5, -3.0), (12.0, -2.0)], dark);
    let jaw = if breathing { 1.5 } else { 0.0 };
    s.line(12.0, -2.0, 16.5, -2.0 + jaw, 1.0, dark);
    s.line(11.0, -6.5, 9.5, -8.5, 1.0, bone_c);
    s.px(13.0, -5.0, rgb(1.0, 0.35, 0.1));
    s.glow(13.0, -5.0, 2.5, rgb(1.0, 0.3, 0.05) * 0.5);
    wing(s, 0.0, 1.0, mem, bone_c);
}
