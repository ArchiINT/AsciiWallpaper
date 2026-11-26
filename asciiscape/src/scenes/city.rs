//! Киберпанк-город под дождём — порт cyberpunk_city.py.
//!
//! Главное отличие от Python-версии — мир **чанковый и бесконечный**:
//! каждый слой зданий разбит на куски по CHUNK колонок, кусок строится
//! детерминированно из (seed, слой, номер куска) и кэшируется. При
//! отдалении/ресайзе достраиваются только новые видимые куски, старые
//! переиспользуются, далёкие выбрасываются из кэша. Высоты зданий заданы
//! в клетках, поэтому чем мельче шрифт, тем больше города видно.

use std::collections::HashMap;

use crate::color::{hsv, rgb, Rgb};
use crate::fx;
use crate::glyphs::gi;
use crate::grid::{Canvas, Grid};
use crate::noise::{fbm, hash3, hash32, smoothstep, unit, Rng};
use crate::scene::{Ctx, Scene};

const CHUNK: i32 = 64;
const WORLD_SEED: u32 = 2087;
const RAIN: [f32; 4] = [0.0, 0.025, 0.06, 0.11];

const WORDS: &[&str] = &[
    "BAR", "HOTEL", "NEON", "RAMEN", "CYBER", "OPEN", "24H", "SUSHI", "CLUB", "TECH", "ZONE", "VOID", "NOODLE",
    "KARAOKE", "PACHINKO", "SAKE", "DATA", "LOVE",
];
const NEON: [Rgb; 6] = [
    rgb(1.0, 0.15, 0.6),
    rgb(0.1, 0.9, 1.0),
    rgb(0.75, 0.3, 1.0),
    rgb(1.0, 0.85, 0.2),
    rgb(0.2, 1.0, 0.55),
    rgb(1.0, 0.4, 0.15),
];
const WINCOL: [Rgb; 4] = [rgb(1.0, 0.8, 0.45), rgb(0.55, 0.85, 1.0), rgb(1.0, 0.55, 0.85), rgb(0.8, 1.0, 0.85)];
const FOG: Rgb = rgb(0.32, 0.10, 0.34);

struct LayerCfg {
    hmin: i32,
    hmax: i32,
    /// потолок высоты как доля от линии земли (чтобы на маленьком экране не было сплошной стены)
    cap: f32,
    wmin: i32,
    wmax: i32,
    gap: i32,
    base: Rgb,
    fogk: f32,
    lit: f32,
    neon: f32,
    bright: f32,
    beacon: f32,
    parallax: f32,
}

/// Слои от дальнего к ближнему.
const LAYERS: [LayerCfg; 4] = [
    // мегабашни на горизонте — видны в основном на больших экранах
    LayerCfg {
        hmin: 30, hmax: 110, cap: 0.92, wmin: 6, wmax: 14, gap: 10, base: rgb(0.085, 0.04, 0.13),
        fogk: 1.0, lit: 0.06, neon: 0.0, bright: 0.35, beacon: 0.5, parallax: 0.06,
    },
    LayerCfg {
        hmin: 10, hmax: 32, cap: 0.45, wmin: 3, wmax: 8, gap: 1, base: rgb(0.10, 0.05, 0.16),
        fogk: 0.95, lit: 0.10, neon: 0.0, bright: 0.45, beacon: 0.25, parallax: 0.15,
    },
    LayerCfg {
        hmin: 14, hmax: 50, cap: 0.70, wmin: 4, wmax: 11, gap: 2, base: rgb(0.05, 0.03, 0.10),
        fogk: 0.75, lit: 0.22, neon: 0.35, bright: 0.8, beacon: 0.3, parallax: 0.4,
    },
    LayerCfg {
        hmin: 18, hmax: 64, cap: 0.85, wmin: 5, wmax: 14, gap: 14, base: rgb(0.025, 0.015, 0.05),
        fogk: 0.55, lit: 0.28, neon: 0.75, bright: 1.0, beacon: 0.2, parallax: 1.0,
    },
];

struct Sign {
    text: Vec<u32>,
    vertical: bool,
    dx: i32,
    dy: i32,
    color: Rgb,
    phase: f32,
    mode: u8,
}

struct Building {
    x: i32,
    w: i32,
    h: i32,
    body: Rgb,
    style: usize,
    lit: f32,
    wcol: Rgb,
    seed: u32,
    antenna: i32,
    beacon_ph: f32,
    step: Option<(i32, i32)>,
    sign: Option<Sign>,
}

/// Заранее найденные индексы глифов (чтобы не искать их в горячих циклах).
struct Gl {
    win: [u32; 3],
    bar: u32,
    bullet: u32,
    middot: u32,
    eq: u32,
    upper: u32,
    full: u32,
    lower: u32,
    sidewalk: u32,
    dash: u32,
    wave2: u32,
    wave: u32,
    minus: u32,
    colon: u32,
    quote: u32,
    o: u32,
    period: u32,
    fslash: u32,
    bslash: u32,
    diag_r: u32,
    diag_l: u32,
    glitch: Vec<u32>,
}

impl Gl {
    fn new() -> Gl {
        Gl {
            win: [gi('▪'), gi('='), gi('¦')],
            bar: gi('|'),
            bullet: gi('•'),
            middot: gi('·'),
            eq: gi('='),
            upper: gi('▀'),
            full: gi('█'),
            lower: gi('▄'),
            sidewalk: gi('▁'),
            dash: gi('─'),
            wave2: gi('≈'),
            wave: gi('~'),
            minus: gi('-'),
            colon: gi(':'),
            quote: gi('\''),
            o: gi('o'),
            period: gi('.'),
            fslash: gi('/'),
            bslash: gi('\\'),
            diag_r: gi('╱'),
            diag_l: gi('╲'),
            glitch: "01#%&@$▓▒░<>/\\".chars().map(gi).collect(),
        }
    }
}

struct Lane {
    y: i32,
    dir: i32,
    speed: f32,
    depth: f32,
    cars: Vec<f32>,
}

struct RoadLane {
    y: i32,
    dir: i32,
    speed: f32,
    len: i32,
    cars: Vec<(f32, Rgb)>,
}

struct Drop {
    x: f32,
    y: f32,
    z: f32,
    land: f32,
}

struct Splash {
    x: f32,
    y: f32,
    age: f32,
    z: f32,
}

pub struct City {
    w: usize,
    h: usize,
    ground: i32,
    gl: Gl,
    cache: HashMap<(usize, i32), Vec<Building>>,
    e: Vec<Rgb>,
    bl: Vec<Rgb>,
    tmp: Vec<Rgb>,
    sky: Vec<Rgb>,
    clouds: Vec<f32>,
    cloud_w: usize,
    lanes: Vec<Lane>,
    road: Vec<RoadLane>,
    drops: Vec<Drop>,
    splash: Vec<Splash>,
    rain_level: usize,
    wind: f32,
    pan: bool,
    cam: f32,
    mouse: Option<(f32, f32)>,
    glitch: f32,
    rng: Rng,
}

// ───────────────────────────── генерация чанка ─────────────────────────────

fn gen_chunk(li: usize, ci: i32) -> Vec<Building> {
    let cfg = &LAYERS[li];
    let mut r = Rng::new(hash3(ci, li as i32, WORLD_SEED) as u64);
    let x1 = (ci + 1) * CHUNK;
    let mut x = ci * CHUNK + r.irange(0, cfg.gap + 1);
    let mut out = Vec::new();
    while x < x1 - 2 {
        let w = r.irange(cfg.wmin, cfg.wmax + 1).min(x1 - x);
        if w < 3 {
            break;
        }
        let h = r.irange(cfg.hmin, cfg.hmax + 1);
        let body = cfg.base * r.range(0.75, 1.3);
        let style = r.irange(0, 3) as usize;
        let lit = cfg.lit * r.range(0.2, 1.7);
        let wcol = WINCOL[r.irange(0, WINCOL.len() as i32) as usize];
        let seed = r.next_u64() as u32;
        let roll = r.f32();
        let (mut antenna, mut step) = (0, None);
        if roll < cfg.beacon && w >= 3 {
            antenna = r.irange(2, 6);
        } else if roll < 0.55 && w >= 5 {
            step = Some((r.irange(1, (w / 3).max(2)), r.irange(1, 4)));
        }
        let beacon_ph = r.range(0.0, 6.0);
        let mut sign = None;
        if cfg.neon > 0.0 && r.chance(cfg.neon) {
            let word = WORDS[r.irange(0, WORDS.len() as i32) as usize];
            let n = word.len() as i32;
            let color = NEON[r.irange(0, NEON.len() as i32) as usize];
            let text: Vec<u32> = word.chars().map(gi).collect();
            let phase = r.range(0.0, 50.0);
            let mode = r.irange(0, 3) as u8;
            if r.chance(0.6) {
                let dx = if r.chance(0.5) { w - 1 } else { 0 };
                sign = Some(Sign { text, vertical: true, dx, dy: 2, color, phase, mode });
            } else if n <= w - 2 {
                let dy = 1 + r.irange(0, 4);
                sign = Some(Sign { text, vertical: false, dx: (w - n) / 2, dy, color, phase, mode });
            }
        }
        out.push(Building { x, w, h, body, style, lit, wcol, seed, antenna, beacon_ph, step, sign });
        x += w + r.irange(0, cfg.gap + 1);
    }
    out
}

// ───────────────────────────── отрисовка зданий ────────────────────────────

#[allow(clippy::too_many_arguments)]
fn draw_building(g: &mut Grid, e: &mut [Rgb], gl: &Gl, b: &Building, cfg: &LayerCfg, off: i32, ground: i32, t: f32) {
    let w = g.w as i32;
    let sx0 = b.x - off;
    if sx0 >= w || sx0 + b.w <= 0 {
        return;
    }
    let hcap = ((ground as f32 * cfg.cap) as i32).max(3);
    let h = b.h.min(hcap);
    let top = (ground - h).max(1);
    let span = (ground - top).max(1) as f32;

    if let Some((inset, sh)) = b.step {
        for y in (top - sh).max(1)..top {
            for lx in inset..(b.w - inset) {
                if let Some(i) = g.at(sx0 + lx, y) {
                    g.bg[i] = b.body;
                    g.ch[i] = 0;
                }
            }
        }
    }

    for y in top..ground {
        let ly = y - top;
        let hz = (ly as f32 / span).powi(2) * cfg.fogk;
        let body = b.body.lerp(FOG, hz);
        let row = y as usize * g.w;
        for lx in 0..b.w {
            let x = sx0 + lx;
            if x < 0 || x >= w {
                continue;
            }
            let i = row + x as usize;
            let bg = if lx == b.w - 1 { body * 1.35 } else { body };
            g.bg[i] = bg;
            g.ch[i] = 0;
            let inner = lx >= 1 && lx < b.w - 1 && ly >= 1 && y < ground - 1;
            let win = inner
                && match b.style {
                    0 => ly % 2 == 1 && lx % 2 == 1,
                    1 => ly % 3 == 1,
                    _ => lx % 3 == 1 && ly % 2 == 1,
                };
            if !win {
                continue;
            }
            g.ch[i] = gl.win[b.style];
            let hh = hash3(lx, ly, b.seed);
            if unit(hh) < b.lit {
                let k = (0.5 + 0.5 * unit(hash32(hh))) * cfg.bright;
                let mut on = true;
                if (hh & 0xff) < 10 {
                    let rate = 0.3 + 2.7 * unit(hash32(hh ^ 0x55));
                    on = (t * rate + 100.0 * unit(hash32(hh ^ 0xabc))).sin() > 0.2;
                }
                let c = b.wcol * k;
                if on {
                    g.fg[i] = c;
                    e[i] += c * 0.12;
                } else {
                    g.fg[i] = c * 0.12;
                }
            } else {
                g.fg[i] = bg * 1.8 + Rgb::splat(0.02);
            }
        }
    }

    // антенна с мигающим огоньком
    if b.antenna > 0 {
        let ax = sx0 + b.w / 2;
        let y0 = (top - b.antenna).max(1);
        for y in y0..top {
            if let Some(i) = g.at(ax, y) {
                g.ch[i] = gl.bar;
                g.fg[i] = rgb(0.22, 0.18, 0.28);
            }
        }
        if (t * 2.2 + b.beacon_ph).sin() > 0.5 {
            if let Some(i) = g.at(ax, y0 - 1) {
                g.ch[i] = gl.bullet;
                g.fg[i] = rgb(1.0, 0.15, 0.1);
                e[i] += rgb(1.4, 0.1, 0.05);
            }
        }
    }

    // неоновая вывеска
    if let Some(s) = &b.sign {
        let n = s.text.len() as i32;
        let fits = if s.vertical { s.dy + n < h - 1 } else { s.dy < h - 1 };
        if fits {
            for (k, &gch) in s.text.iter().enumerate() {
                let k = k as i32;
                let (lx, ly) = if s.vertical { (s.dx, s.dy + k) } else { (s.dx + k, s.dy) };
                let Some(i) = g.at(sx0 + lx, top + ly) else { continue };
                let on = match s.mode {
                    0 => (t * 13.0 + s.phase).sin() * (t * 7.3 + s.phase * 2.0).sin() > -0.75,
                    1 => (t * 1.7 + s.phase).sin() > -0.4,
                    _ => (t * 6.0 + s.phase - k as f32).rem_euclid((n + 4) as f32) < n as f32,
                };
                let kk = if on { 1.0 } else { 0.13 };
                g.ch[i] = gch;
                g.fg[i] = s.color * kk + Rgb::splat(0.25 * kk);
                e[i] += s.color * (kk * 1.3);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_layer(
    g: &mut Grid,
    e: &mut [Rgb],
    cache: &mut HashMap<(usize, i32), Vec<Building>>,
    gl: &Gl,
    li: usize,
    off: i32,
    ground: i32,
    t: f32,
) {
    let cfg = &LAYERS[li];
    let c0 = off.div_euclid(CHUNK);
    let c1 = (off + g.w as i32).div_euclid(CHUNK);
    for ci in c0..=c1 {
        let bs = cache.entry((li, ci)).or_insert_with(|| gen_chunk(li, ci));
        for b in bs.iter() {
            draw_building(g, e, gl, b, cfg, off, ground, t);
        }
    }
}

fn draw_flyers(g: &mut Grid, e: &mut [Rgb], lanes: &mut [Lane], gl: &Gl, dt: f32, far: bool) {
    let wf = g.w as f32;
    for ln in lanes.iter_mut() {
        if (ln.depth < 0.5) != far {
            continue;
        }
        for x in ln.cars.iter_mut() {
            *x += ln.dir as f32 * ln.speed * dt;
            if *x > wf + 25.0 {
                *x -= wf + 50.0;
            } else if *x < -25.0 {
                *x += wf + 50.0;
            }
        }
        let (y, d, dr) = (ln.y, ln.depth, ln.dir);
        let trail = if dr > 0 { rgb(0.9, 0.2, 0.5) } else { rgb(0.2, 0.6, 1.0) };
        for &xf in &ln.cars {
            let x = xf as i32;
            // шлейф «длинной выдержки»
            for k in 1..12 {
                if let Some(i) = g.at(x - dr * (k + 2), y) {
                    e[i] += trail * (0.10 * d * (1.0 - k as f32 / 12.0));
                }
            }
            let parts = [
                (x - dr * 2, if far { gl.middot } else { gl.eq }, rgb(1.0, 0.15, 0.1), Some(rgb(1.2, 0.1, 0.05))),
                (x - dr, gl.upper, rgb(0.3, 0.25, 0.38), None),
                (x, if far { gl.middot } else { gl.bullet }, rgb(1.0, 0.95, 0.8), Some(rgb(1.5, 1.3, 1.0))),
            ];
            for (cx, ch, fg, em) in parts {
                if far && em.is_none() {
                    continue;
                }
                if let Some(i) = g.at(cx, y) {
                    g.ch[i] = ch;
                    g.fg[i] = fg * (0.5 + 0.5 * d);
                    if let Some(em) = em {
                        e[i] += em * d;
                    }
                }
            }
        }
    }
}

fn spawn_drop(r: &mut Rng, w: f32, h: f32, ground: f32, fresh: bool) -> Drop {
    let z = r.f32().powf(1.5);
    Drop {
        x: r.range(-0.3 * w, 1.3 * w),
        y: if fresh { r.range(-8.0, 0.0) } else { r.range(-h, h) },
        z,
        land: ground + (h - 1.0 - ground) * z * r.range(0.8, 1.0),
    }
}

// ───────────────────────────────── сцена ──────────────────────────────────

impl City {
    pub fn new() -> City {
        City {
            w: 0,
            h: 0,
            ground: 0,
            gl: Gl::new(),
            cache: HashMap::new(),
            e: Vec::new(),
            bl: Vec::new(),
            tmp: Vec::new(),
            sky: Vec::new(),
            clouds: Vec::new(),
            cloud_w: 1,
            lanes: Vec::new(),
            road: Vec::new(),
            drops: Vec::new(),
            splash: Vec::new(),
            rain_level: 2,
            wind: -0.25,
            pan: true,
            cam: 0.0,
            mouse: None,
            glitch: 0.0,
            rng: Rng::new(42),
        }
    }

    /// Ресайз НЕ трогает кэш зданий и камеру — мир тот же, просто виден шире.
    fn resize(&mut self, w: usize, h: usize) {
        self.w = w;
        self.h = h;
        let sh = ((h as f32 * 0.18) as i32).clamp(3, 36);
        let ground = (h as i32 - sh).max(2);
        self.ground = ground;
        let gf = ground as f32;
        let n = w * h;
        self.e = vec![Rgb::BLACK; n];
        self.bl = vec![Rgb::BLACK; n];
        self.tmp = vec![Rgb::BLACK; n];

        let (top, mid, hor) = (rgb(0.02, 0.01, 0.06), rgb(0.10, 0.03, 0.17), rgb(0.42, 0.11, 0.33));
        self.sky = (0..h)
            .map(|y| {
                let yy = y as f32 / gf;
                if yy < 0.55 {
                    top.lerp(mid, (yy / 0.55).clamp(0.0, 1.0).powf(1.2))
                } else {
                    mid.lerp(hor, ((yy - 0.55) / 0.45).clamp(0.0, 1.0).powf(1.6))
                }
            })
            .collect();

        // облака: текстура вдвое шире экрана, дальше просто скроллится
        self.cloud_w = (w * 2).max(1);
        self.clouds = vec![0.0; h * self.cloud_w];
        for y in 0..h {
            let vert = smoothstep(0.75, 0.05, y as f32 / gf);
            if vert <= 0.0 {
                continue;
            }
            for x in 0..self.cloud_w {
                let tex = fbm(x as f32 * 0.035, y as f32 * 0.11, 5, 3);
                self.clouds[y * self.cloud_w + x] = smoothstep(0.48, 0.78, tex) * vert;
            }
        }

        // воздушные трассы: их число растёт с высотой экрана
        let r = &mut self.rng;
        let nl = ((gf * 0.38 / 6.0) as usize).max(3);
        self.lanes.clear();
        for i in 0..nl {
            let fy = 0.22 + 0.38 * i as f32 / (nl - 1) as f32;
            let depth = if i % 3 == 0 { 0.35 } else { 1.0 };
            let cnt = r.irange(2, 5) as usize * (1 + w / 200);
            let cars = (0..cnt).map(|_| r.range(0.0, w as f32 + 40.0)).collect();
            let speed = r.range(10.0, 26.0) * (0.5 + depth * 0.5);
            self.lanes.push(Lane { y: (gf * fy) as i32, dir: if i % 2 == 1 { 1 } else { -1 }, speed, depth, cars });
        }

        // полосы дороги: чем выше улица, тем их больше
        self.road.clear();
        let (mut y, mut j) = (ground + 2, 0);
        while y <= h as i32 - 2 {
            let k = (y - ground) as f32 / sh as f32;
            let cnt = (w / 45).max(2);
            let cars = (0..cnt).map(|_| (r.range(0.0, w as f32 + 30.0), hsv(r.f32(), 0.55, 0.3 + 0.15 * k))).collect();
            self.road.push(RoadLane {
                y,
                dir: if j % 2 == 0 { -1 } else { 1 },
                speed: 10.0 + 14.0 * k,
                len: 4 + (4.0 * k) as i32,
                cars,
            });
            y += 3;
            j += 1;
        }

        let total = ((w * h) as f32 * RAIN[RAIN.len() - 1]) as usize;
        self.drops.clear();
        for _ in 0..total {
            self.drops.push(spawn_drop(&mut self.rng, w as f32, h as f32, gf, false));
        }
        self.splash.clear();
    }

    fn draw_moon(&self, g: &mut Grid, par: f32) {
        let (w, h) = (self.w as f32, self.h as f32);
        let (mcx, mcy) = (w * 0.78 - par * 2.0, h * 0.17);
        let r = (h * 0.10).clamp(3.0, 18.0);
        let moon = rgb(1.0, 0.62, 0.82);
        let reach = r * 5.0;
        let y0 = (mcy - reach).max(0.0) as usize;
        let y1 = ((mcy + reach).max(0.0) as usize).min(self.ground as usize);
        let x0 = (mcx - reach * 2.0).max(0.0) as usize;
        let x1 = ((mcx + reach * 2.0).max(0.0) as usize).min(self.w);
        for y in y0..y1 {
            for x in x0..x1 {
                let (fx, fy) = (x as f32, y as f32);
                let d = (((fx - mcx) * 0.5).powi(2) + (fy - mcy).powi(2)).sqrt();
                let i = y * self.w + x;
                if d < r {
                    // кратеры — шум в координатах самой луны (не зависит от масштаба), край темнее
                    let (u, v) = ((fx - mcx) * 0.5 / r, (fy - mcy) / r);
                    let craters = fbm(u * 3.0 + 7.0, v * 3.0 + 7.0, 4, 11);
                    let limb = (1.0 - (d / r).powi(2)).max(0.0).sqrt();
                    let tex = (0.45 + 0.7 * craters) * (0.6 + 0.4 * limb);
                    g.bg[i] = moon * (0.8 * tex);
                } else {
                    g.bg[i] += moon * (0.22 * (-(d - r) / (r * 0.9)).exp());
                }
            }
        }
    }

    fn cloud_scroll(&self, t: f32) -> usize {
        (t * 1.6 + self.cam * 0.05).max(0.0) as usize
    }

    fn draw_clouds(&self, g: &mut Grid, t: f32) {
        let scroll = self.cloud_scroll(t);
        let gr = (self.ground as usize).min(self.h);
        let (base, glow) = (rgb(0.07, 0.025, 0.10), rgb(0.30, 0.07, 0.22));
        for y in 0..gr {
            let ccol = base + glow * (y as f32 / gr as f32);
            let crow = y * self.cloud_w;
            for x in 0..self.w {
                let cd = self.clouds[crow + (x + scroll) % self.cloud_w];
                if cd > 0.0 {
                    let i = y * self.w + x;
                    g.bg[i] = g.bg[i].lerp(ccol, cd * 0.88);
                }
            }
        }
    }

    fn draw_beams(&self, g: &mut Grid, t: f32) {
        let scroll = self.cloud_scroll(t);
        let gf = self.ground as f32;
        let beams = [(0.22f32, 0.0f32, rgb(0.35, 0.45, 0.7)), (0.63, 2.0, rgb(0.6, 0.3, 0.6))];
        for (ox, ph, col) in beams {
            let th = 0.55 * (t * 0.33 + ph).sin();
            let (s, c) = th.sin_cos();
            let ox = self.w as f32 * ox;
            for y in 0..(self.ground as usize).min(self.h) {
                let dy = gf - y as f32;
                let fall = (-dy / (gf * 0.9)).exp();
                for x in 0..self.w {
                    let dx = (x as f32 - ox) * 0.5;
                    let along = dx * s + dy * c;
                    if along <= 0.0 {
                        continue;
                    }
                    let a = (dx * c - dy * s) / along; // ≈ угол от оси луча
                    if a.abs() > 0.12 {
                        continue;
                    }
                    let cd = self.clouds[y * self.cloud_w + (x + scroll) % self.cloud_w];
                    let beam = (-(a / 0.03).powi(2)).exp() * fall * (1.0 + 2.5 * cd);
                    g.bg[y * self.w + x] += col * (beam * 0.22);
                }
            }
        }
    }

    fn street(&mut self, g: &mut Grid, t: f32, dt: f32) {
        let (w, h, ground) = (self.w, self.h as i32, self.ground);
        let sh = h - ground;
        let road = rgb(0.02, 0.015, 0.035);

        // отражение: строка ground+k ← строка ground-k, с рябью
        for k in 1..sh {
            let src = (ground - k).max(0) as usize;
            let dst = (ground + k) as usize;
            let kf = k as f32 / sh as f32;
            let ripple = ((k as f32 * 1.3 + t * 2.7).sin() * (0.5 + 1.5 * kf)).round() as i32;
            let fade = 0.85 - 0.45 * kf;
            for x in 0..w {
                let sx = (x as i32 - ripple).rem_euclid(w as i32) as usize;
                let (si, di) = (src * w + sx, dst * w + x);
                let rf = if g.ch[si] != 0 { g.fg[si] * fade } else { Rgb::BLACK };
                let lum = rf.max_c();
                g.bg[di] = road + g.bg[si] * (fade * 0.7);
                g.ch[di] = if lum > 0.25 {
                    self.gl.wave2
                } else if lum > 0.1 {
                    self.gl.wave
                } else if lum > 0.05 {
                    self.gl.minus
                } else {
                    0
                };
                g.fg[di] = rf * 1.3;
                let se = self.e[si];
                self.e[di] += se * (fade * 0.6);
            }
        }

        // тротуар
        let row = ground as usize * w;
        for x in 0..w {
            g.ch[row + x] = self.gl.sidewalk;
            g.fg[row + x] = rgb(0.35, 0.25, 0.4);
            g.bg[row + x] = rgb(0.06, 0.04, 0.08);
        }

        // разметка
        for (j, ln) in self.road.iter().enumerate() {
            let my = ln.y + 2;
            if j % 2 == 0 && my < h - 1 {
                for x in 0..w {
                    if ((x as f32 + self.cam * 4.0) as i32).rem_euclid(10) < 4 {
                        let i = my as usize * w + x;
                        g.ch[i] = self.gl.dash;
                        g.fg[i] = rgb(0.35, 0.32, 0.2);
                    }
                }
            }
        }

        // машины
        let wf = w as f32;
        for ln in self.road.iter_mut() {
            for car in ln.cars.iter_mut() {
                car.0 += ln.dir as f32 * ln.speed * dt;
                if car.0 > wf + 30.0 {
                    car.0 -= wf + 60.0;
                } else if car.0 < -30.0 {
                    car.0 += wf + 60.0;
                }
            }
            let (y, dr, len) = (ln.y, ln.dir, ln.len);
            for &(xf, body) in &ln.cars {
                let x = xf as i32;
                for i in 0..len {
                    let cx = x - dr * i;
                    if let Some(k) = g.at(cx, y) {
                        g.ch[k] = self.gl.full;
                        g.fg[k] = body;
                    }
                    if i >= 1 && i <= len - 3 && y - 1 > ground {
                        if let Some(k) = g.at(cx, y - 1) {
                            g.ch[k] = self.gl.lower;
                            g.fg[k] = body * 0.8;
                        }
                    }
                }
                let (front, rear) = (x, x - dr * (len - 1));
                if let Some(k) = g.at(front, y) {
                    g.fg[k] = rgb(1.0, 0.95, 0.75);
                    self.e[k] += rgb(2.0, 1.8, 1.3);
                }
                if let Some(k) = g.at(rear, y) {
                    g.fg[k] = rgb(1.0, 0.1, 0.05);
                    self.e[k] += rgb(1.4, 0.08, 0.04);
                }
                for i in 1..16 {
                    let f = (1.0 - i as f32 / 16.0).powi(2);
                    let bx = front + dr * i;
                    if let Some(k) = g.at(bx, y) {
                        self.e[k] += rgb(0.6, 0.55, 0.4) * f;
                    }
                    if let Some(k) = g.at(bx, y + 1) {
                        self.e[k] += rgb(0.3, 0.27, 0.2) * f;
                    }
                }
            }
        }
    }

    fn cursor_light(&mut self, g: &mut Grid, t: f32) {
        let Some((mx, my)) = self.mouse else { return };
        let lc = hsv(0.83 + 0.12 * (t * 0.7).sin(), 0.8, 1.0);
        let r = (self.h as f32 * 0.16).max(6.0);
        let y0 = (my - 3.0 * r).max(0.0) as usize;
        let y1 = ((my + 3.0 * r).max(0.0) as usize).min(self.h);
        let x0 = (mx - 6.0 * r).max(0.0) as usize;
        let x1 = ((mx + 6.0 * r).max(0.0) as usize).min(self.w);
        for y in y0..y1 {
            for x in x0..x1 {
                let (dx, dy) = ((x as f32 - mx) * 0.5, y as f32 - my);
                let l = (-(dx * dx + dy * dy) / (r * r)).exp();
                let i = y * self.w + x;
                g.bg[i] += lc * (l * 0.28);
                if g.ch[i] != 0 {
                    g.fg[i] += lc * (l * 0.55);
                }
            }
        }
        if let Some(i) = g.at(mx as i32, my as i32) {
            self.e[i] += lc * 3.0;
        }
    }

    fn rain(&mut self, g: &mut Grid, t: f32, dt: f32) {
        let (w, h) = (self.w as i32, self.h as i32);
        let (wf, hf, gf) = (self.w as f32, self.h as f32, self.ground as f32);
        let n_act = (self.drops.len() as f32 * RAIN[self.rain_level] / RAIN[RAIN.len() - 1]) as usize;
        let wind = self.wind;
        let slant = if wind.abs() < 0.15 {
            self.gl.bar
        } else if wind < 0.0 {
            self.gl.fslash
        } else {
            self.gl.bslash
        };
        let rz = (hf * 0.13).clamp(4.0, 14.0);
        let mouse = self.mouse;

        for k in 0..n_act {
            let d = &mut self.drops[k];
            let vy = 28.0 + 48.0 * d.z;
            d.y += vy * dt;
            d.x += wind * vy * dt * 2.0;
            // энергетический зонт: капли выталкиваются на окружность
            if let Some((mx, my)) = mouse {
                let (ax, ay) = ((d.x - mx) * 0.5, d.y - my);
                let dist = (ax * ax + ay * ay).sqrt() + 1e-6;
                if dist < rz {
                    let s = rz / dist;
                    d.x = mx + ax * s * 2.0;
                    d.y = my + ay * s;
                }
            }
            if d.y >= d.land {
                if self.splash.len() < 4000 {
                    self.splash.push(Splash { x: d.x, y: d.land, age: 0.0, z: d.z });
                }
                let nd = spawn_drop(&mut self.rng, wf, hf, gf, true);
                d.x = nd.x;
                d.y = nd.y;
            }
            let (xi, yi) = (d.x.floor() as i32, d.y.floor() as i32);
            if xi < 0 || xi >= w || yi < 0 || yi >= h {
                continue;
            }
            let i = yi as usize * self.w + xi as usize;
            let ch = if d.z > 0.55 {
                slant
            } else if d.z > 0.25 {
                self.gl.colon
            } else {
                self.gl.quote
            };
            let col = rgb(0.45, 0.55, 0.8) * (0.25 + 0.75 * d.z) + self.bl[i] * 1.8;
            g.ch[i] = ch;
            g.fg[i] = col;
            if d.z > 0.7 && yi > 0 {
                let j = i - self.w;
                g.ch[j] = slant;
                g.fg[j] = col * 0.5;
            }
        }

        for s in self.splash.iter_mut() {
            s.age += dt;
        }
        self.splash.retain(|s| s.age < 0.18);
        for s in &self.splash {
            if let Some(i) = g.at(s.x as i32, s.y as i32) {
                g.ch[i] = if s.age < 0.07 { self.gl.o } else { self.gl.period };
                g.fg[i] = rgb(0.5, 0.6, 0.85) * (0.4 + 0.6 * s.z) + self.bl[i];
            }
        }

        // контур зонта
        if let (Some((mx, my)), true) = (mouse, self.rain_level > 0) {
            let lc = hsv(0.83 + 0.12 * (t * 0.7).sin(), 0.7, 1.0);
            let n = (rz * 5.0) as i32;
            for k in 0..n {
                let a = -1.35 + 2.7 * k as f32 / (n - 1) as f32;
                let (ux, uy) = ((mx + a.sin() * rz * 2.0) as i32, (my - a.cos() * rz) as i32);
                if let Some(i) = g.at(ux, uy) {
                    let shimmer = 0.5 + 0.5 * (a * 9.0 - t * 6.0).sin();
                    g.ch[i] = if a.abs() < 0.45 {
                        self.gl.dash
                    } else if a < 0.0 {
                        self.gl.diag_r
                    } else {
                        self.gl.diag_l
                    };
                    g.fg[i] = lc * (0.25 + 0.5 * shimmer);
                }
            }
        }
    }

    fn do_glitch(&mut self, g: &mut Grid) {
        let (w, h) = (self.w, self.h);
        for _ in 0..(h / 4).max(1) {
            let y0 = self.rng.irange(0, h as i32) as usize;
            let hh = self.rng.irange(1, 4) as usize;
            let s = self.rng.irange(0, (w / 4).max(1) as i32) as usize;
            for y in y0..(y0 + hh).min(h) {
                let r = y * w..(y + 1) * w;
                g.ch[r.clone()].rotate_right(s);
                g.fg[r.clone()].rotate_right(s);
                g.bg[r].rotate_right(s);
            }
        }
        // хроматическая аберрация: красный вправо, синий влево
        for y in 0..h {
            let row = y * w;
            for x in (1..w).rev() {
                g.fg[row + x].r = g.fg[row + x - 1].r;
            }
            for x in 0..w - 1 {
                g.fg[row + x].b = g.fg[row + x + 1].b;
            }
        }
        for _ in 0..w * h / 50 {
            let i = self.rng.irange(0, (w * h) as i32) as usize;
            g.ch[i] = self.gl.glitch[self.rng.irange(0, self.gl.glitch.len() as i32) as usize];
            g.fg[i] = rgb(0.2, 1.0, 0.8);
        }
    }
}

impl Scene for City {
    fn name(&self) -> &'static str {
        "cyberpunk city"
    }

    fn help(&self) -> &'static [&'static str] {
        &[
            "мышь — неоновый фонарь + зонт от дождя, параллакс",
            "клик — глитч   колесо — ветер   r — дождь   p — панорама",
        ]
    }

    fn frame(&mut self, c: &mut Canvas, cx: &Ctx) {
        let g = &mut c.layers[0];
        if g.w != self.w || g.h != self.h {
            self.resize(g.w, g.h);
        }
        if self.w < 2 || self.h < 4 {
            return;
        }
        let (t, dt) = (cx.t, cx.dt);
        let w = self.w as i32;
        let ground = self.ground;

        for &k in &cx.input.keys {
            match k {
                'r' => self.rain_level = (self.rain_level + 1) % RAIN.len(),
                'p' => self.pan = !self.pan,
                _ => {}
            }
        }
        self.wind = (self.wind - cx.input.wheel * 0.08).clamp(-0.9, 0.9);
        if !cx.input.clicks.is_empty() {
            self.glitch = 0.45;
        }
        self.mouse = match (cx.input.mouse, self.mouse) {
            (Some((x, y)), Some((sx, sy))) => {
                let a = (dt * 12.0).min(1.0);
                Some((sx + (x - sx) * a, sy + (y - sy) * a))
            }
            (m, _) => m,
        };
        if self.pan {
            self.cam += dt * 2.5;
        }
        let par = self.mouse.map(|(mx, _)| mx / w as f32 - 0.5).unwrap_or(0.0);

        self.e.fill(Rgb::BLACK);
        g.ch.fill(0);
        g.fg.fill(Rgb::BLACK);
        for y in 0..self.h {
            let c = self.sky[y];
            g.bg[y * self.w..(y + 1) * self.w].fill(c);
        }

        self.draw_moon(g, par);
        self.draw_clouds(g, t);
        self.draw_beams(g, t);

        let mut offs = [0i32; LAYERS.len()];
        for (li, cfg) in LAYERS.iter().enumerate() {
            let off = (self.cam * cfg.parallax * 4.0 + par * 40.0 * cfg.parallax).floor() as i32;
            offs[li] = off;
            draw_layer(g, &mut self.e, &mut self.cache, &self.gl, li, off, ground, t);
            if li == 1 {
                draw_flyers(g, &mut self.e, &mut self.lanes, &self.gl, dt, true);
            }
            if li == 2 {
                draw_flyers(g, &mut self.e, &mut self.lanes, &self.gl, dt, false);
            }
        }
        // выбрасываем далёкие чанки, чтобы кэш не рос бесконечно
        if self.cache.len() > 512 {
            self.cache.retain(|&(li, ci), _| {
                let lo = offs[li].div_euclid(CHUNK) - 8;
                let hi = (offs[li] + w).div_euclid(CHUNK) + 8;
                ci >= lo && ci <= hi
            });
        }

        self.street(g, t, dt);
        self.cursor_light(g, t);

        fx::bloom(&self.e, self.w, self.h, 2 + self.w / 80, 1 + self.h / 60, &mut self.tmp, &mut self.bl);
        for i in 0..self.w * self.h {
            let b = self.bl[i];
            g.bg[i] += b * 0.9;
            g.fg[i] += b * 0.6;
        }

        self.rain(g, t, dt);

        if self.glitch > 0.0 {
            self.do_glitch(g);
            self.glitch -= dt;
        }
    }
}
