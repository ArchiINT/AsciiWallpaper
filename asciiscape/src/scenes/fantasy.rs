//! Тёмное фэнтези: проклятая долина под луной.
//!
//! Мир живёт в мировых координатах (x = колонка мира, 0 — центр экрана),
//! всё расставлено детерминированно хэшами: при отдалении открываются
//! новые дома, деревья, башня мага, кладбище — а не перестраивается всё.
//!
//! По дороге ходят путники, рыцари, маги, скелеты и некроманты; свет и
//! тьма при встрече сражаются, иногда приходят целые отряды. Клик — молния
//! (отбрасывает всех рядом), колесо — ветер (замедляет идущих).

use std::f32::consts::TAU;

use super::rig::{self, Anim, Look as Pal, Spr};
use super::sprites::{self, Library, Sheet};
use crate::assets::{assets, Frame};
use crate::color::{rgb, Rgb};
use crate::fx;
use crate::glyphs::{braille, braille_bit, gi};
use crate::grid::{Canvas, Grid, Pixels};
use crate::noise::{fbm, hash3, smoothstep, unit, Rng};
use crate::scene::{Ctx, Layout, Scene};

const SEED: u32 = 666;
const CASTLE_WX: i32 = 8;
const VILLAGE: (i32, i32) = (-100, -30);
const TOWER_WX: i32 = 74;
const CIRCLE_WX: i32 = -46;
const GRAVES: (i32, i32) = (20, 58);
const MAX_UNITS: usize = 48;
const GRAVITY: f32 = 45.0;

/// Слой символов один (0), поверх него — пиксельный слой с живностью.
const L_BASE: usize = 0;
/// Сторона пикселя в долях ширины клетки.
const PIXEL: f32 = 0.5;

const MOONS: [Rgb; 3] = [rgb(0.95, 0.28, 0.16), rgb(0.88, 0.88, 0.78), rgb(0.45, 0.75, 1.0)];

const CASTLE: [&str; 14] = [
    r"                  !                  ",
    r"                  ^                  ",
    r"         !       /X\       !         ",
    r"         ^      /XXX\      ^         ",
    r"        /X\    /XXXXX\    /X\        ",
    r"       /XXX\   |XXwXX|   /XXX\       ",
    r"       |XwX|   |XXXXX|   |XwX|       ",
    r"   !   |XXX|  n|XXwXX|n  |XXX|   !   ",
    r"   ^   |XXX|nnn|XXXXX|nnn|XwX|   ^   ",
    r"  /X\  |XwX|XXX|XXwXX|XXX|XXX|  /X\  ",
    r"  |w|nn|XXX|XwX|XXXXX|XwX|XXX|nn|w|  ",
    r"  |X|XX|XXX|XXX|XX^XX|XXX|XwX|XX|X|  ",
    r" n|X|XX|XXX|XXX|X|X|X|XXX|XXX|XX|X|n ",
    r"XXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXX",
];

// ─────────────────────────── статичный слой ───────────────────────────

struct Static {
    w: usize,
    h: usize,
    solid: Vec<bool>,
    glyph: Vec<bool>,
    ch: Vec<u32>,
    fg: Vec<Rgb>,
    bg: Vec<Rgb>,
}

impl Static {
    fn new(w: usize, h: usize) -> Static {
        let n = w * h;
        Static {
            w,
            h,
            solid: vec![false; n],
            glyph: vec![false; n],
            ch: vec![0; n],
            fg: vec![Rgb::BLACK; n],
            bg: vec![Rgb::BLACK; n],
        }
    }

    fn idx(&self, x: i32, y: i32) -> Option<usize> {
        if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
            Some(y as usize * self.w + x as usize)
        } else {
            None
        }
    }

    /// c == 0 — убрать символ (оставить только заливку)
    fn put(&mut self, x: i32, y: i32, c: u32, fg: Rgb, solid: Option<Rgb>) {
        let Some(i) = self.idx(x, y) else { return };
        self.glyph[i] = c != 0;
        self.ch[i] = c;
        self.fg[i] = fg;
        if let Some(b) = solid {
            self.solid[i] = true;
            self.bg[i] = b;
        }
    }

    fn compose(&self, g: &mut Grid) {
        for i in 0..self.w * self.h {
            if self.solid[i] {
                g.paint(i, self.bg[i]);
                if !self.glyph[i] {
                    g.ch[i] = 0;
                }
            }
            if self.glyph[i] {
                g.ch[i] = self.ch[i];
                g.fg[i] = self.fg[i];
            }
        }
    }
}

fn branch_char(ang: f32) -> char {
    let a = (ang.to_degrees() + 180.0).rem_euclid(180.0);
    if !(22.0..=158.0).contains(&a) {
        '|'
    } else if a < 68.0 {
        '/'
    } else if a < 112.0 {
        '_'
    } else {
        '\\'
    }
}

/// Рекурсивное мёртвое дерево; толстые части — сплошной силуэт.
#[allow(clippy::too_many_arguments)]
fn draw_tree(s: &mut Static, r: &mut Rng, mut x: f32, mut y: f32, mut ang: f32, len: f32, thick: f32, depth: i32, col: Rgb, solid: Rgb) {
    for _ in 0..(len as i32) {
        ang = (ang + r.normal() * 0.12).clamp(-1.15, 1.15);
        let (nx, ny) = (x + ang.sin() * 2.0, y - ang.cos());
        let steps = ((nx - x).abs().max((ny - y).abs()) * 1.5).max(1.0) as i32;
        for st in 0..steps {
            let k = st as f32 / steps as f32;
            let (px, py) = ((x + (nx - x) * k).floor() as i32, (y + (ny - y) * k).floor() as i32);
            if thick >= 1.5 {
                let hw = thick as i32;
                for dx in -hw..=hw {
                    s.put(px + dx, py, 0, col, Some(solid));
                }
                s.put(px - hw - 1, py, gi(if r.chance(0.25) { '(' } else { '|' }), col * 1.8, None);
                s.put(px + hw + 1, py, gi(if r.chance(0.25) { ')' } else { '|' }), col * 2.5, None);
            } else {
                s.put(px, py, gi(branch_char(ang)), col * if thick > 0.7 { 1.6 } else { 1.2 }, None);
            }
        }
        x = nx;
        y = ny;
    }
    if depth <= 0 || len < 2.0 {
        s.put(x.floor() as i32, y.floor() as i32, gi(if r.chance(0.5) { '\'' } else { ',' }), col * 1.3, None);
        return;
    }
    let n = if r.chance(0.7) { 2 } else { 3 };
    for i in 0..n {
        let da = r.range(0.35, 0.8) * if i % 2 == 1 { 1.0 } else { -1.0 } + r.normal() * 0.15;
        let sub = len * r.range(0.55, 0.78);
        draw_tree(s, r, x, y, ang + da, sub, thick * 0.6, depth - 1, col, solid);
    }
}

// ───────────────────────────── ландшафт ──────────────────────────────

fn base_ridge(wx: i32, hf: f32) -> f32 {
    let x = wx as f32;
    hf * 0.60 - hf * 0.22 * (fbm(x * 0.025, 3.3, 5, 2) - 0.3) + hf * 0.025 * (x * 0.19).sin().abs()
}

fn ridge_at(wx: i32, hf: f32) -> f32 {
    let half = (CASTLE[0].len() / 2) as f32 - 1.0;
    let plateau = (hf * 0.40).min(base_ridge(CASTLE_WX, hf) - hf * 0.08);
    let d = (wx - CASTLE_WX).abs() as f32;
    if d <= half {
        return plateau;
    }
    let cone = plateau + (d - half) * 0.55 + (unit(hash3(wx, 5, SEED)) - 0.5) * 0.8;
    base_ridge(wx, hf).min(cone)
}

fn hills_at(wx: i32, hf: f32) -> f32 {
    let x = wx as f32;
    hf * 0.66 + hf * 0.035 * (x * 0.05).sin() + hf * 0.02 * (x * 0.13 + 1.0).sin()
}

// ───────────────────────────── персонажи ─────────────────────────────

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Knight,
    Mage,
    Skeleton,
    Necro,
    Lantern,
    Stag,
}

#[derive(Clone, Copy, PartialEq)]
enum Team {
    Light,
    Dark,
    Neutral,
}

struct Unit {
    kind: Kind,
    team: Team,
    pal: Pal,
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    dir: i32,
    speed: f32,
    hp: f32,
    airborne: bool,
    stun: f32,
    cool: f32,
    attack: f32,
    cast: f32,
    step: f32,
    dead: Option<f32>,
    phase: f32,
    hurt: f32,
    walking: bool,
}

impl Unit {
    fn alive(&self) -> bool {
        self.dead.is_none()
    }
}

struct Proj {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    team: Team,
    col: Rgb,
    life: f32,
}

#[derive(Clone, Copy, PartialEq)]
enum PK {
    Spark,
    Smoke,
    Soul,
    Fire,
    Magic,
    Rune,
    Bone,
}

struct Part {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    life: f32,
    max: f32,
    kind: PK,
    col: Rgb,
}

struct Fly {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    ph: f32,
    wisp: bool,
}

struct Bat {
    x: f32,
    y: f32,
    v: f32,
    ph: f32,
}

struct Dragon {
    x: f32,
    y: f32,
    dir: i32,
    breath: f32,
}

struct Meteor {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    life: f32,
}

/// (world x, y, символ, яркость)
type Bolt = (Vec<(i32, i32, u32, f32)>, f32);

pub struct Fantasy {
    w: usize,
    h: usize,
    cam: i32,
    gtop: i32,
    road: i32,
    back: Static,
    front: Static,
    front_occ: Vec<bool>,
    cells: Vec<(f32, f32)>,
    lib: Library,
    castle_win: Vec<(usize, f32)>,
    house_win: Vec<(usize, f32)>,
    chimneys: Vec<(i32, i32)>,
    crystal: Option<(i32, i32)>,
    circle: Option<(i32, i32)>,
    stars: Vec<(usize, f32, f32)>,
    clouds: Vec<f32>,
    cloud_w: usize,
    fog: Vec<f32>,
    fog_sp: Vec<f32>,
    fog_band: Vec<f32>,
    gbase: Vec<i32>,
    gtip: Vec<i32>,
    jit: Vec<f32>,
    gshade: Vec<f32>,
    flowers: Vec<usize>,
    shrooms: Vec<(usize, f32)>,
    e: Vec<Rgb>,
    bl: Vec<Rgb>,
    tmp: Vec<Rgb>,
    units: Vec<Unit>,
    projs: Vec<Proj>,
    parts: Vec<Part>,
    flies: Vec<Fly>,
    bats: Vec<Bat>,
    dragon: Option<Dragon>,
    meteors: Vec<Meteor>,
    bolts: Vec<Bolt>,
    flash: f32,
    blast: Option<(f32, f32, f32)>,
    drops: Vec<(f32, f32, f32)>,
    rain: bool,
    aurora: bool,
    wind: f32,
    wind_now: f32,
    moon_i: usize,
    mouse: Option<(f32, f32)>,
    rng: Rng,
    next_traveler: f32,
    next_battle: f32,
    next_dragon: f32,
    next_storm: f32,
    next_meteor: f32,
    beam: f32,
    next_beam: f32,
}

impl Fantasy {
    pub fn new() -> Fantasy {
        // ASCIISCAPE_DEMO=1 — сразу битва и дракон (для отладки и показа)
        let demo = std::env::var_os("ASCIISCAPE_DEMO").is_some();
        Fantasy {
            w: 0,
            h: 0,
            cam: 0,
            gtop: 0,
            road: 0,
            back: Static::new(0, 0),
            front: Static::new(0, 0),
            front_occ: Vec::new(),
            cells: vec![(8.0, 17.0)],
            lib: Library::load(sprites::default_dir()),
            castle_win: Vec::new(),
            house_win: Vec::new(),
            chimneys: Vec::new(),
            crystal: None,
            circle: None,
            stars: Vec::new(),
            clouds: Vec::new(),
            cloud_w: 1,
            fog: Vec::new(),
            fog_sp: Vec::new(),
            fog_band: Vec::new(),
            gbase: Vec::new(),
            gtip: Vec::new(),
            jit: Vec::new(),
            gshade: Vec::new(),
            flowers: Vec::new(),
            shrooms: Vec::new(),
            e: Vec::new(),
            bl: Vec::new(),
            tmp: Vec::new(),
            units: Vec::new(),
            projs: Vec::new(),
            parts: Vec::new(),
            flies: Vec::new(),
            bats: Vec::new(),
            dragon: None,
            meteors: Vec::new(),
            bolts: Vec::new(),
            flash: 0.0,
            blast: None,
            drops: Vec::new(),
            rain: false,
            aurora: true,
            wind: 0.6,
            wind_now: 0.6,
            moon_i: 0,
            mouse: None,
            rng: Rng::new(SEED as u64),
            next_traveler: 1.5,
            next_battle: if demo { 0.5 } else { 14.0 },
            next_dragon: if demo { 3.0 } else { 25.0 },
            next_storm: 8.0,
            next_meteor: 6.0,
            beam: 0.0,
            next_beam: 12.0,
        }
    }

    // ───────────────────────── построение мира ──────────────────────────

    fn resize(&mut self, w: usize, h: usize) {
        self.w = w;
        self.h = h;
        let (wf, hf) = (w as f32, h as f32);
        let cam = -(w as i32) / 2;
        self.cam = cam;
        self.gtop = (hf * 0.745) as i32;
        self.road = self.gtop - 1;
        let gtop = self.gtop;
        let n = w * h;
        self.e = vec![Rgb::BLACK; n];
        self.bl = vec![Rgb::BLACK; n];
        self.tmp = vec![Rgb::BLACK; n];
        self.castle_win.clear();
        self.house_win.clear();
        self.chimneys.clear();
        self.crystal = None;
        self.circle = None;

        let mut back = Static::new(w, h);
        let mut front = Static::new(w, h);

        // горы
        let ridge: Vec<f32> = (0..w).map(|sx| ridge_at(sx as i32 + cam, hf)).collect();
        let mcol = rgb(0.035, 0.03, 0.06);
        for sx in 0..w {
            let wx = sx as i32 + cam;
            let r = ridge[sx].max(0.0) as i32;
            for y in r.max(0)..h as i32 {
                let c = mcol * (1.0 + 0.6 * (y - r) as f32 / hf);
                back.put(sx as i32, y, 0, c, Some(c));
            }
            let sl = ridge[(sx + 1).min(w - 1)] as i32 - ridge[sx.saturating_sub(1)] as i32;
            let ch = if sl == 0 { '_' } else if sl < 0 { '/' } else { '\\' };
            let bg = mcol;
            back.put(sx as i32, r, gi(ch), rgb(0.25, 0.12, 0.18), Some(bg));
            let lit = if sl >= 0 { 1.0 } else { 0.55 };
            for y in (r + 1)..h as i32 {
                let hh = hash3(wx, y, SEED ^ 0x51);
                if unit(hh) < 0.10 {
                    let tc = ['\'', '.', ',', ':', '^'][(hh % 5) as usize];
                    let bgc = mcol * (1.0 + 0.6 * (y - r) as f32 / hf);
                    back.put(sx as i32, y, gi(tc), rgb(0.12, 0.06, 0.09) * (lit * (1.0 - (y - r) as f32 / hf)), Some(bgc));
                }
            }
        }

        // замок на плато
        let csx = CASTLE_WX - cam;
        if csx > -40 && csx < w as i32 + 40 {
            let base = ridge_at(CASTLE_WX, hf) as i32;
            let dark = rgb(0.012, 0.008, 0.018);
            let edge = rgb(0.20, 0.07, 0.10);
            let ch_ = CASTLE.len() as i32;
            let x0 = csx - (CASTLE[0].len() / 2) as i32;
            for (r, row) in CASTLE.iter().enumerate() {
                let y = base - ch_ + 2 + r as i32;
                let chars: Vec<char> = row.chars().collect();
                for (c, &k) in chars.iter().enumerate() {
                    let x = x0 + c as i32;
                    match k {
                        ' ' => {}
                        'X' => back.put(x, y, 0, dark, Some(dark)),
                        'w' => {
                            back.put(x, y, gi('▪'), rgb(1.0, 0.5, 0.1), Some(dark));
                            if let Some(i) = back.idx(x, y) {
                                self.castle_win.push((i, self.rng.range(0.0, 50.0)));
                            }
                        }
                        'n' => back.put(x, y, gi('▄'), dark * 4.0, None),
                        '!' => back.put(x, y, gi('|'), edge * 0.7, None),
                        _ => {
                            let lit = k == '\\' || (k == '|' && c > 0 && chars[c - 1] == 'X');
                            let solid = if k == '^' { None } else { Some(dark) };
                            back.put(x, y, gi(k), edge * if lit { 1.6 } else { 0.9 }, solid);
                        }
                    }
                }
            }
        }

        // холмы
        let hills: Vec<i32> = (0..w).map(|sx| hills_at(sx as i32 + cam, hf) as i32).collect();
        let hcol = rgb(0.02, 0.025, 0.035);
        for sx in 0..w {
            let wx = sx as i32 + cam;
            for y in hills[sx].max(0)..h as i32 {
                back.put(sx as i32, y, 0, hcol, Some(hcol));
            }
            back.put(sx as i32, hills[sx], gi(if wx.rem_euclid(3) != 0 { '~' } else { '-' }), rgb(0.07, 0.09, 0.1), Some(hcol));
        }
        // мёртвые деревья на холмах
        let tcol = rgb(0.03, 0.03, 0.045);
        for sx in 4..w.saturating_sub(4) {
            let wx = sx as i32 + cam;
            if hash3(wx, 11, SEED) % 18 == 0 {
                let mut r = Rng::new(hash3(wx, 12, SEED) as u64);
                let ang = r.normal() * 0.15;
                let len = r.range(hf * 0.04, hf * 0.09);
                draw_tree(&mut back, &mut r, sx as f32, hills[sx] as f32, ang, len, 0.9, 3, rgb(0.07, 0.05, 0.08), tcol);
            }
        }

        // дома (деревня слева от замка, одиночные хутора дальше)
        let a = assets();
        const HC: i32 = 34;
        for c in (cam.div_euclid(HC) - 1)..=((cam + w as i32).div_euclid(HC) + 1) {
            let mut r = Rng::new(hash3(c, 21, SEED) as u64);
            let wx0 = c * HC;
            let village = wx0 >= VILLAGE.0 && wx0 <= VILLAGE.1;
            if !r.chance(if village { 0.95 } else { 0.22 }) {
                continue;
            }
            let hx = wx0 + r.irange(3, HC - 6);
            if (hx - TOWER_WX).abs() < 14 || (hx - CIRCLE_WX).abs() < 6 {
                continue;
            }
            let fr = a.get(if r.chance(0.5) { "cottage" } else { "cottage2" }).frame(if r.chance(0.5) { 1 } else { -1 }, 0);
            let base = hills_at(hx, hf) as i32 + 1;
            self.put_structure(&mut back, fr, hx - cam - fr.w / 2, base - (fr.h - 1));
        }
        // башня мага
        let tsx = TOWER_WX - cam;
        if tsx > -10 && tsx < w as i32 + 10 {
            let fr = a.get("tower").frame(1, 0);
            let base = hills_at(TOWER_WX, hf) as i32 + 1;
            self.put_structure(&mut back, fr, tsx - fr.w / 2, base - (fr.h - 1));
        }

        // передний план: деревья-великаны (каждые ~160 колонок мира)
        let bark = rgb(0.012, 0.01, 0.015);
        let rim = rgb(0.11, 0.045, 0.065);
        for k in -8..=8 {
            let wx = -112 + k * 160 + (hash3(k, 31, SEED) % 24) as i32;
            let sx = wx - cam;
            if sx < -30 || sx > w as i32 + 30 {
                continue;
            }
            let mut r = Rng::new(hash3(wx, 32, SEED) as u64);
            let ang = if sx < w as i32 / 2 { 0.22 } else { -0.3 };
            let len = (hf * 0.22).clamp(9.0, 34.0);
            draw_tree(&mut front, &mut r, sx as f32, hf - 1.0, ang, len, 2.5, 5, rim, bark);
        }
        // кладбище
        for wx in GRAVES.0..GRAVES.1 {
            let hh = hash3(wx, 41, SEED);
            if hh % 6 != 0 {
                continue;
            }
            let gy = gtop + 1 + (hh / 7 % 3) as i32;
            let name = if (hh / 21) % 2 == 0 { "cross" } else { "tomb" };
            let fr = a.get(name).frame(1, 0);
            self.put_structure(&mut front, fr, wx - cam - fr.w / 2, gy - (fr.h - 1));
        }
        // каменный круг
        let csx = CIRCLE_WX - cam;
        if csx > -15 && csx < w as i32 + 15 {
            let cy = gtop + 3;
            let fr = a.get("stone").frame(1, 0);
            for k in 0..7 {
                let an = k as f32 / 7.0 * TAU + 0.3;
                let (x, y) = (csx + (an.cos() * 10.0) as i32, cy + (an.sin() * 1.6).round() as i32);
                self.put_structure(&mut front, fr, x, y - (fr.h - 1));
            }
            self.circle = Some((CIRCLE_WX, cy));
        }
        self.front_occ = (0..n).map(|i| front.solid[i] || front.glyph[i]).collect();
        self.back = back;
        self.front = front;

        // трава
        self.gbase = (0..w)
            .map(|sx| {
                let wx = sx as i32 + cam;
                let v = hf * 0.012 * (wx as f32 * 0.07).sin() + (unit(hash3(wx, 51, SEED)) - 0.5) * 1.2;
                gtop + v.round().max(0.0) as i32
            })
            .collect();
        self.gtip = (0..w)
            .map(|sx| {
                let wx = sx as i32 + cam;
                let hh = hash3(wx, 52, SEED);
                let blade = if unit(hh) < 0.35 { 1 } else { 0 };
                self.gbase[sx] - blade
            })
            .collect();
        self.jit = vec![0.0; n];
        self.gshade = vec![0.0; n];
        self.flowers.clear();
        self.shrooms.clear();
        for y in 0..h {
            for sx in 0..w {
                let wx = sx as i32 + cam;
                let i = y * w + sx;
                self.jit[i] = (unit(hash3(wx, y as i32, 53)) - 0.5) * 0.9;
                self.gshade[i] = 0.6 + 0.55 * unit(hash3(wx, y as i32, 54));
                if (y as i32) > self.gbase[sx] && !self.front_occ[i] {
                    let u = unit(hash3(wx, y as i32, 55));
                    if u < 0.012 {
                        self.flowers.push(i);
                    } else if u < 0.018 && (y as i32) > self.gbase[sx] + 1 {
                        self.shrooms.push((i, u * 1000.0));
                    }
                }
            }
        }

        // звёзды (не рядом с луной)
        let (mcx, mcy, mr) = self.moon_geom();
        self.stars.clear();
        for y in 0..(hf * 0.6) as usize {
            for sx in 0..w {
                let wx = sx as i32 + cam;
                let hh = hash3(wx, y as i32, 61);
                let d = (((sx as f32 - mcx) * 0.5).powi(2) + (y as f32 - mcy).powi(2)).sqrt();
                if unit(hh) < 1.0 / 55.0 && d > mr * 1.6 {
                    self.stars.push((y * w + sx, unit(hash32_(hh)) * 50.0, unit(hash32_(hh ^ 7)).powi(3)));
                }
            }
        }

        // облака и туман — текстуры вдвое шире экрана, скроллятся
        self.cloud_w = (w * 2).max(1);
        let cw = self.cloud_w;
        self.clouds = vec![0.0; h * cw];
        self.fog = vec![0.0; h * cw];
        self.fog_sp = vec![0.0; h * cw];
        for y in 0..h {
            let vy = smoothstep(0.55, 0.1, y as f32 / hf);
            for x in 0..cw {
                let i = y * cw + x;
                if vy > 0.0 {
                    self.clouds[i] = smoothstep(0.5, 0.8, fbm(x as f32 * 0.03, y as f32 * 0.12, 5, 1)) * vy;
                }
                if y as f32 > hf * 0.4 {
                    self.fog[i] = fbm(x as f32 * 0.045, y as f32 * 0.22, 4, 5);
                    self.fog_sp[i] = unit(hash3(x as i32, y as i32, 71));
                }
            }
        }
        self.fog_band = (0..h)
            .map(|y| {
                let y = y as f32;
                (-((y - hf * 0.68) / (hf * 0.09)).powi(2)).exp() * 0.9
                    + (-((y - hf * 0.52) / (hf * 0.05)).powi(2)).exp() * 0.4
            })
            .collect();

        // светлячки, мыши, дождь
        let nf = (w * h / 160).max(25);
        let r = &mut self.rng;
        self.flies = (0..nf)
            .map(|_| Fly {
                x: r.range(cam as f32, (cam + w as i32) as f32),
                y: r.range(hf * 0.45, hf * 0.95),
                vx: 0.0,
                vy: 0.0,
                ph: r.range(0.0, 100.0),
                wisp: r.chance(0.15),
            })
            .collect();
        self.bats = (0..5)
            .map(|_| Bat { x: r.range(-wf, wf), y: r.range(hf * 0.1, hf * 0.4), v: r.range(8.0, 16.0), ph: r.range(0.0, 6.0) })
            .collect();
        self.drops = (0..w * h / 18).map(|_| (r.range(0.0, wf), r.range(0.0, hf), r.f32())).collect();

        let road = self.road as f32;
        for u in self.units.iter_mut() {
            if !u.airborne {
                u.y = road;
            }
        }
    }

    fn put_structure(&mut self, s: &mut Static, fr: &Frame, left: i32, top: i32) {
        let dark = rgb(0.015, 0.012, 0.022);
        let roof = rgb(0.20, 0.08, 0.08);
        let stone = rgb(0.16, 0.15, 0.20);
        for c in &fr.cells {
            let (x, y) = (left + c.dx, top + c.dy);
            match c.role {
                b'X' => s.put(x, y, 0, dark, Some(dark)),
                b'R' => s.put(x, y, c.glyph, roof, Some(dark)),
                b'S' => s.put(x, y, c.glyph, stone, Some(dark)),
                b'C' => {
                    s.put(x, y, c.glyph, stone * 0.8, Some(dark));
                    self.chimneys.push((x + self.cam, y - 1));
                }
                b'D' => s.put(x, y, c.glyph, rgb(0.22, 0.13, 0.07), Some(dark)),
                b'W' => {
                    s.put(x, y, c.glyph, rgb(1.0, 0.6, 0.2), Some(dark));
                    if let Some(i) = s.idx(x, y) {
                        self.house_win.push((i, self.rng.range(0.0, 50.0)));
                    }
                }
                b'g' => {
                    s.put(x, y, c.glyph, rgb(0.7, 0.5, 1.0), None);
                    self.crystal = Some((x + self.cam, y));
                }
                _ => s.put(x, y, c.glyph, stone, None),
            }
        }
    }

    fn moon_geom(&self) -> (f32, f32, f32) {
        let (wf, hf) = (self.w as f32, self.h as f32);
        (wf * 0.70, hf * 0.20, (hf * 0.115).clamp(3.5, 20.0))
    }

    fn sx(&self, wx: f32) -> i32 {
        (wx - self.cam as f32).floor() as i32
    }

    // ───────────────────────────── события ──────────────────────────────

    fn spawn_unit(&mut self, kind: Kind, x: f32, dir: i32) {
        if self.units.len() >= MAX_UNITS {
            return;
        }
        let r = &mut self.rng;
        let capes = [rgb(0.45, 0.06, 0.08), rgb(0.10, 0.16, 0.42), rgb(0.08, 0.28, 0.16), rgb(0.35, 0.28, 0.08)];
        let mut pal = Pal::default();
        let (team, speed, hp) = match kind {
            Kind::Knight => {
                pal.metal = rgb(0.50, 0.54, 0.62);
                pal.cape = capes[r.irange(0, 4) as usize];
                pal.shield = if r.chance(0.5) { rgb(0.55, 0.45, 0.18) } else { rgb(0.42, 0.45, 0.52) };
                (Team::Light, 7.0, 6.0)
            }
            Kind::Mage => {
                pal.robe = rgb(0.34, 0.36, 0.48);
                pal.glow = rgb(0.55, 0.8, 1.0);
                (Team::Light, 5.8, 4.0)
            }
            Kind::Skeleton => {
                pal.bone = rgb(0.70, 0.68, 0.56);
                pal.eye = rgb(0.35, 1.0, 0.45);
                pal.metal = rgb(0.38, 0.32, 0.26);
                (Team::Dark, 6.5, 4.0)
            }
            Kind::Necro => {
                pal.robe = rgb(0.24, 0.10, 0.30);
                pal.glow = rgb(0.4, 1.0, 0.35);
                (Team::Dark, 5.5, 4.0)
            }
            Kind::Lantern => {
                pal.robe = rgb(0.30, 0.22, 0.15);
                pal.metal = rgb(0.22, 0.17, 0.12);
                pal.glow = rgb(1.0, 0.75, 0.35);
                (Team::Neutral, 3.6, f32::INFINITY)
            }
            Kind::Stag => {
                pal.glow = rgb(0.6, 0.9, 1.0);
                (Team::Neutral, 6.5, f32::INFINITY)
            }
        };
        let u = Unit {
            kind,
            team,
            pal,
            x,
            y: self.road as f32,
            vx: 0.0,
            vy: 0.0,
            dir,
            speed: speed * r.range(0.85, 1.15),
            hp,
            airborne: false,
            stun: 0.0,
            cool: r.range(0.0, 1.0),
            attack: 0.0,
            cast: 0.0,
            step: r.range(0.0, 3.0),
            dead: None,
            phase: r.range(0.0, 10.0),
            hurt: 0.0,
            walking: false,
        };
        self.units.push(u);
    }

    fn edges(&self) -> (f32, f32) {
        (self.cam as f32 - 6.0, (self.cam + self.w as i32) as f32 + 6.0)
    }

    fn spawn_traveler(&mut self) {
        let (l, r) = self.edges();
        let from_left = self.rng.chance(0.5);
        let (x, dir) = if from_left { (l, 1) } else { (r, -1) };
        let roll = self.rng.f32();
        let (kind, n) = if roll < 0.30 {
            (Kind::Lantern, 1)
        } else if roll < 0.48 {
            (Kind::Knight, self.rng.irange(1, 3))
        } else if roll < 0.62 {
            (Kind::Mage, 1)
        } else if roll < 0.80 {
            (Kind::Skeleton, self.rng.irange(1, 4))
        } else if roll < 0.88 {
            (Kind::Necro, 1)
        } else {
            (Kind::Stag, 1)
        };
        for i in 0..n {
            self.spawn_unit(kind, x - dir as f32 * i as f32 * 4.0, dir);
        }
    }

    fn spawn_battle(&mut self) {
        let (l, r) = self.edges();
        let light_left = self.rng.chance(0.5);
        let (lx, ld, dx, dd) = if light_left { (l, 1, r, -1) } else { (r, -1, l, 1) };
        let nk = self.rng.irange(2, 5);
        let nm = self.rng.irange(0, 2);
        let ns = self.rng.irange(3, 6);
        let nn = self.rng.irange(0, 2);
        for i in 0..nk {
            let off = i as f32 * 4.0 + self.rng.range(0.0, 2.0);
            self.spawn_unit(Kind::Knight, lx - ld as f32 * off, ld);
        }
        for i in 0..nm {
            self.spawn_unit(Kind::Mage, lx - ld as f32 * (nk as f32 * 4.0 + 5.0 + i as f32 * 4.0), ld);
        }
        for i in 0..ns {
            let off = i as f32 * 3.5 + self.rng.range(0.0, 2.0);
            self.spawn_unit(Kind::Skeleton, dx - dd as f32 * off, dd);
        }
        for i in 0..nn {
            self.spawn_unit(Kind::Necro, dx - dd as f32 * (ns as f32 * 3.5 + 5.0 + i as f32 * 4.0), dd);
        }
    }

    fn spawn_dragon(&mut self) {
        let (l, r) = self.edges();
        let dir = if self.rng.chance(0.5) { 1 } else { -1 };
        let hf = self.h as f32;
        self.dragon = Some(Dragon {
            x: if dir > 0 { l - 12.0 } else { r + 12.0 },
            y: self.rng.range(hf * 0.10, hf * 0.28),
            dir,
            breath: 0.0,
        });
    }

    fn burst(&mut self, x: f32, y: f32, n: usize, kind: PK, col: Rgb, speed: f32) {
        for _ in 0..n {
            let a = self.rng.range(0.0, TAU);
            let s = self.rng.range(0.3, 1.0) * speed;
            let life = self.rng.range(0.3, 0.8);
            self.parts.push(Part { x, y, vx: a.cos() * s * 2.0, vy: a.sin() * s - speed * 0.3, life, max: life, kind, col });
        }
    }

    /// Молния в точку экрана (tx, ty). near=false — далёкая, без последствий.
    fn strike(&mut self, tx: i32, ty: i32, near: bool) {
        let w = self.w as i32;
        let mut cells = Vec::new();
        let mut x = tx + if near { self.rng.irange(-w / 8, w / 8 + 1) } else { self.rng.irange(-6, 7) };
        for y in 0..=ty {
            let remaining = (ty - y + 1) as f32;
            let drift = (tx - x) as f32 / remaining;
            let step = (drift + self.rng.normal() * 1.1).round().clamp(-2.0, 2.0) as i32;
            let c = if step == 0 { '|' } else if step > 0 { '\\' } else { '/' };
            cells.push((x + self.cam, y, gi(c), 1.0));
            x += step;
            if self.rng.chance(0.08) && y < ty - 3 {
                let (mut bx, sgn) = (x, if self.rng.chance(0.5) { 1 } else { -1 });
                for by in (y + 1)..(ty.min(y + self.rng.irange(3, 9))) {
                    bx += sgn * self.rng.irange(0, 3);
                    cells.push((bx + self.cam, by, gi(if sgn > 0 { '\\' } else { '/' }), 0.6));
                }
            }
        }
        cells.push((tx + self.cam, ty, gi('*'), 1.0));
        self.bolts.push((cells, 0.0));
        if !near {
            self.flash = self.flash.max(0.4);
            return;
        }
        self.flash = 1.0;
        self.blast = Some((tx as f32, ty as f32, 0.0));
        let wx = (tx + self.cam) as f32;
        self.burst(wx, ty as f32, 24, PK::Spark, rgb(0.8, 0.8, 1.0), 14.0);
        // ударная волна: всех рядом подбрасывает и отбрасывает от точки удара
        let road = self.road as f32;
        for u in self.units.iter_mut() {
            if !u.alive() {
                continue;
            }
            let dx = u.x - wx;
            let dy = (u.y - 1.0) - ty as f32;
            let d = ((dx * 0.5).powi(2) + dy * dy).sqrt();
            let rr = 16.0;
            if d < rr {
                let k = 1.0 - d / rr;
                let s = if dx >= 0.0 { 1.0 } else { -1.0 };
                u.airborne = true;
                u.vx = s * (10.0 + 34.0 * k);
                u.vy = -(8.0 + 20.0 * k);
                u.y = u.y.min(road);
                u.hp -= 4.0 * k;
                u.attack = 0.0;
                u.cast = 0.0;
            }
        }
        for p in self.projs.iter_mut() {
            p.life = p.life.min(0.05);
        }
    }

    // ───────────────────────────── симуляция ────────────────────────────

    fn update_units(&mut self, t: f32, dt: f32) {
        let road = self.road as f32;
        let wind = self.wind_now;
        let snap: Vec<(f32, Team, bool)> = self.units.iter().map(|u| (u.x, u.team, u.alive() && !u.airborne)).collect();
        let fighting: Vec<f32> = self.units.iter().filter(|u| u.alive() && (u.attack > 0.0 || u.cast > 0.0)).map(|u| u.x).collect();
        let mut hits: Vec<(usize, f32, f32)> = Vec::new();
        let mut casts: Vec<(f32, f32, f32, Team, Rgb)> = Vec::new();
        let mut sparks: Vec<(f32, f32)> = Vec::new();
        let mut deaths: Vec<usize> = Vec::new();

        for (i, u) in self.units.iter_mut().enumerate() {
            if let Some(d) = u.dead.as_mut() {
                *d += dt;
                continue;
            }
            u.cool -= dt;
            u.hurt -= dt;
            u.attack -= dt;
            u.cast -= dt;
            if u.airborne {
                u.x += u.vx * dt;
                u.y += u.vy * dt;
                u.vy += GRAVITY * dt;
                u.vx *= 1.0 - 0.6 * dt;
                if u.y >= road {
                    u.y = road;
                    u.airborne = false;
                    u.stun = 0.9;
                    u.vx = 0.0;
                    sparks.push((u.x, road));
                }
                continue;
            }
            u.y = road;
            if u.hp <= 0.0 {
                deaths.push(i);
                continue;
            }
            if u.stun > 0.0 {
                u.stun -= dt;
                continue;
            }
            // ветер: против ветра идти тяжелее, но тормозит он всех
            let wf = 1.0 / (1.0 + 0.3 * wind.abs() + 0.45 * (-wind * u.dir as f32).max(0.0));

            let enemy = match u.team {
                Team::Light => Some(Team::Dark),
                Team::Dark => Some(Team::Light),
                Team::Neutral => None,
            };
            let mut best: Option<(usize, f32)> = None;
            if let Some(et) = enemy {
                for (j, &(x, team, ok)) in snap.iter().enumerate() {
                    if ok && team == et {
                        let d = (x - u.x).abs();
                        if d < 70.0 && best.map_or(true, |b| d < b.1) {
                            best = Some((j, d));
                        }
                    }
                }
            }
            let mut moved = 0.0;
            match (u.kind, best) {
                (Kind::Knight | Kind::Skeleton, Some((j, d))) => {
                    u.dir = if snap[j].0 > u.x { 1 } else { -1 };
                    if d <= 3.2 {
                        if u.cool <= 0.0 {
                            u.cool = 0.75 + 0.5 * unit(hash3(i as i32, (t * 10.0) as i32, 3));
                            u.attack = 0.35;
                            hits.push((j, 1.0, u.dir as f32));
                            sparks.push((u.x + u.dir as f32 * 2.0, road - 1.0));
                        }
                    } else {
                        moved = u.dir as f32 * u.speed * 1.6 * wf * dt;
                    }
                }
                (Kind::Mage | Kind::Necro, Some((j, d))) => {
                    u.dir = if snap[j].0 > u.x { 1 } else { -1 };
                    if d < 30.0 {
                        if u.cool <= 0.0 {
                            u.cool = 2.2 + unit(hash3(i as i32, (t * 10.0) as i32, 4));
                            u.cast = 0.6;
                            casts.push((u.x + u.dir as f32 * 2.0, road - 2.5, snap[j].0, u.team, u.pal.glow));
                        }
                        if d < 12.0 {
                            moved = -u.dir as f32 * u.speed * 0.6 * wf * dt;
                        }
                    } else {
                        moved = u.dir as f32 * u.speed * wf * dt;
                    }
                }
                _ => {
                    // путники убегают от драки
                    if u.team == Team::Neutral {
                        if let Some(&fx) = fighting.iter().min_by(|a, b| (*a - u.x).abs().total_cmp(&(*b - u.x).abs())) {
                            if (fx - u.x).abs() < 26.0 {
                                u.dir = if u.x >= fx { 1 } else { -1 };
                                moved = u.dir as f32 * u.speed * 1.8 * wf * dt;
                            }
                        }
                    }
                    if moved == 0.0 {
                        moved = u.dir as f32 * u.speed * wf * dt;
                    }
                }
            }
            u.x += moved;
            u.step += moved.abs();
            u.walking = moved != 0.0;
        }

        for (j, dmg, dir) in hits {
            if let Some(v) = self.units.get_mut(j) {
                if v.alive() && !v.airborne {
                    v.hp -= dmg;
                    v.x += dir * 0.8;
                    v.hurt = 0.15;
                }
            }
        }
        for (x, y) in sparks {
            let c = rgb(1.0, 0.85, 0.5);
            self.burst(x, y, 6, PK::Spark, c, 8.0);
        }
        for (x, y, tx, team, col) in casts {
            let dx = tx - x;
            let flight = (dx.abs() / 22.0).clamp(0.6, 1.8);
            let g = 14.0;
            self.projs.push(Proj { x, y, vx: dx / flight, vy: -0.5 * g * flight, team, col, life: 3.0 });
            self.burst(x, y, 5, PK::Magic, col, 5.0);
        }
        for i in deaths {
            let (x, team, kind) = {
                let u = &mut self.units[i];
                u.dead = Some(0.0);
                (u.x, u.team, u.kind)
            };
            let soul = if team == Team::Light { rgb(0.8, 0.9, 1.0) } else { rgb(0.4, 1.0, 0.5) };
            self.parts.push(Part { x, y: road - 2.0, vx: 0.0, vy: -3.0, life: 3.0, max: 3.0, kind: PK::Soul, col: soul });
            if kind == Kind::Skeleton {
                self.burst(x, road - 1.0, 6, PK::Bone, rgb(0.7, 0.68, 0.56), 6.0);
            }
        }

        // уходят за край или окончательно истлели
        let (l, r) = self.edges();
        self.units.retain(|u| {
            let gone = (u.x < l - 25.0 && u.dir < 0) || (u.x > r + 25.0 && u.dir > 0);
            !gone && u.dead.map_or(true, |d| d < 7.0)
        });
    }

    fn update_projs(&mut self, dt: f32) {
        let road = self.road as f32;
        let wind = self.wind_now;
        let mut bursts: Vec<(f32, f32, Rgb)> = Vec::new();
        for p in self.projs.iter_mut() {
            p.life -= dt;
            p.vx += wind * 6.0 * dt;
            p.vy += 14.0 * dt;
            p.x += p.vx * dt;
            p.y += p.vy * dt;
            let mut hit = p.y >= road + 0.5 || p.life <= 0.0;
            for u in self.units.iter_mut() {
                if !u.alive() || u.team == p.team || u.team == Team::Neutral || hit {
                    continue;
                }
                if (u.x - p.x).abs() < 1.6 && (p.y - (u.y - 1.0)).abs() < 2.0 {
                    hit = true;
                    u.hp -= 2.0;
                    u.hurt = 0.2;
                    if !u.airborne {
                        u.airborne = true;
                        u.vx = p.vx.signum() * 12.0;
                        u.vy = -9.0;
                    }
                }
            }
            if hit {
                bursts.push((p.x, p.y.min(road), p.col));
                p.life = -1.0;
            }
        }
        self.projs.retain(|p| p.life > 0.0);
        for (x, y, c) in bursts {
            self.burst(x, y, 16, PK::Magic, c, 10.0);
        }
        // шлейф
        let trail: Vec<(f32, f32, Rgb)> = self.projs.iter().map(|p| (p.x, p.y, p.col)).collect();
        for (x, y, c) in trail {
            let life = 0.35;
            self.parts.push(Part { x, y, vx: 0.0, vy: 0.0, life, max: life, kind: PK::Magic, col: c * 0.7 });
        }
    }

    fn update_parts(&mut self, t: f32, dt: f32) {
        let road = self.road as f32;
        let wind = self.wind_now;
        for p in self.parts.iter_mut() {
            p.life -= dt;
            match p.kind {
                PK::Spark | PK::Magic | PK::Fire => {
                    p.vy += 22.0 * dt;
                    p.vx *= 1.0 - 1.5 * dt;
                }
                PK::Bone => {
                    p.vy += 30.0 * dt;
                    if p.y >= road {
                        p.y = road;
                        p.vy = 0.0;
                        p.vx = 0.0;
                    }
                }
                PK::Smoke => {
                    p.vx += (wind * 3.0 - p.vx) * dt;
                    p.vy = -2.2;
                }
                PK::Soul => {
                    p.vx = (t * 2.0 + p.max * 7.0 + p.y).sin() * 1.5 + wind;
                }
                PK::Rune => {}
            }
            p.x += p.vx * dt;
            p.y += p.vy * dt;
        }
        self.parts.retain(|p| p.life > 0.0);
        if self.parts.len() > 3000 {
            let k = self.parts.len() - 3000;
            self.parts.drain(0..k);
        }
    }

    // ───────────────────────────── кадр ─────────────────────────────────

    /// Основной слой: небо, луна, горы, замок, деревня, туман, дорога, дальняя трава.
    #[allow(clippy::too_many_lines)]
    fn draw_base(&mut self, g: &mut Grid, t: f32) {
        let (w, h) = (self.w, self.h);
        let hf = h as f32;
        let cam = self.cam;
        let moon = MOONS[self.moon_i];
        let (mcx, mcy, mr) = self.moon_geom();
        self.e.fill(Rgb::BLACK);

        // небо + гало луны
        let top = rgb(0.005, 0.01, 0.03);
        let hor = rgb(0.09, 0.05, 0.11);
        for y in 0..h {
            let base = top.lerp(hor, (y as f32 / hf).powf(1.4));
            for x in 0..w {
                let i = y * w + x;
                g.ch[i] = 0;
                g.fg[i] = Rgb::BLACK;
                let d = (((x as f32 - mcx) * 0.5).powi(2) + (y as f32 - mcy).powi(2)).sqrt();
                let dd = (d - mr).max(0.0);
                g.bg[i] = base + moon * (0.35 * (-dd / (mr * 1.1)).exp() + 0.08 * (-dd / (mr * 4.0)).exp());
            }
        }
        // северное сияние (то разгорается, то гаснет)
        let aur = if self.aurora { smoothstep(0.15, 0.85, 0.5 + 0.5 * (t * 0.05 + 1.0).sin()) } else { 0.0 };
        if aur > 0.01 {
            for y in 0..(hf * 0.5) as usize {
                for x in 0..w {
                    let wx = (x as i32 + cam) as f32;
                    let yb = hf * (0.13 + 0.05 * (wx * 0.02 + t * 0.2).sin() + 0.03 * (wx * 0.05 - t * 0.13).sin());
                    let dy = y as f32 - yb;
                    let band = if dy < 0.0 { (dy / (hf * 0.07)).exp() } else { (-(dy / (hf * 0.025)).powi(2)).exp() };
                    if band < 0.02 {
                        continue;
                    }
                    let rays = 0.7 + 0.3 * (wx * 0.12 + t * 0.6 + (wx * 0.03).sin() * 2.0).sin();
                    let k = band * rays * aur;
                    let col = rgb(0.1, 0.9, 0.5).lerp(rgb(0.55, 0.2, 0.9), (-dy / (hf * 0.10)).clamp(0.0, 1.0));
                    g.bg[y * w + x] += col * (k * 0.11);
                }
            }
        }
        // звёзды
        let (dot, star, plus) = (gi('.'), gi('*'), gi('+'));
        for &(i, ph, b) in &self.stars {
            let tw = 0.5 + 0.5 * (t * (1.0 + b * 3.0) + ph).sin();
            let br = (0.15 + 0.85 * b) * (0.4 + 0.6 * tw);
            g.ch[i] = if br > 0.75 { plus } else if br > 0.4 { star } else { dot };
            g.fg[i] = rgb(0.75, 0.78, 0.95) * br;
        }
        // диск луны
        let ramp: Vec<u32> = " .:-=+*#".chars().map(gi).collect();
        let (y0, y1) = ((mcy - mr).max(0.0) as usize, ((mcy + mr + 1.0) as usize).min(h));
        let (x0, x1) = ((mcx - mr * 2.0).max(0.0) as usize, ((mcx + mr * 2.0 + 1.0) as usize).min(w));
        for y in y0..y1 {
            for x in x0..x1 {
                let (u, v) = ((x as f32 - mcx) * 0.5 / mr, (y as f32 - mcy) / mr);
                let d = (u * u + v * v).sqrt();
                if d >= 1.0 {
                    continue;
                }
                let limb = (1.0 - d * d).sqrt();
                let shade = (0.55 + 0.6 * fbm(u * 2.5 + 9.0, v * 2.5 + 9.0, 4, 9)) * (0.55 + 0.45 * limb);
                let i = y * w + x;
                g.bg[i] = moon * (shade * 0.85);
                g.ch[i] = ramp[((shade * 5.0) as usize).min(7)];
                g.fg[i] = moon * (shade * 1.15).min(1.0);
            }
        }
        // облака (края подсвечены луной)
        let scroll = (t * 1.2).max(0.0) as usize;
        for y in 0..(hf * 0.6) as usize {
            for x in 0..w {
                let cd = self.clouds[y * self.cloud_w + (x + scroll) % self.cloud_w];
                if cd <= 0.0 {
                    continue;
                }
                let i = y * w + x;
                let d = (((x as f32 - mcx) * 0.5).powi(2) + (y as f32 - mcy).powi(2)).sqrt();
                let rim = (-(d - mr).max(0.0) / (mr * 1.5)).exp();
                let cc = rgb(0.03, 0.025, 0.045) + moon * (0.25 * rim);
                g.bg[i] = g.bg[i].lerp(cc, cd * 0.92);
                if cd > 0.45 {
                    g.ch[i] = 0;
                }
            }
        }
        // летучие мыши
        for b in &self.bats {
            let bx = b.x as i32;
            let by = (b.y + 1.5 * (t * 2.0 + b.ph).sin()) as i32;
            let wing = if (t * 18.0 + b.ph).sin() > 0.0 { "^v^" } else { "-v-" };
            for (k, c) in wing.chars().enumerate() {
                if let Some(i) = g.at(bx + k as i32, by) {
                    g.ch[i] = gi(c);
                    g.fg[i] = rgb(0.12, 0.06, 0.12);
                }
            }
        }

        // горы, замок, холмы, дома
        self.back.compose(g);
        for &(i, ph) in &self.castle_win {
            let mut fl = 0.65 + 0.35 * (t * 7.0 + ph).sin() * (t * 3.1 + ph * 2.0).sin();
            if (t * 0.2 + ph).sin() < -0.9 {
                fl *= 0.1;
            }
            g.fg[i] = rgb(1.0, 0.45, 0.1) * fl;
            self.e[i] += rgb(1.0, 0.4, 0.08) * (fl * 0.9);
        }
        for &(i, ph) in &self.house_win {
            let fl = 0.75 + 0.25 * (t * 5.0 + ph).sin() * (t * 2.3 + ph).sin();
            g.fg[i] = rgb(1.0, 0.62, 0.22) * fl;
            self.e[i] += rgb(0.9, 0.5, 0.15) * (fl * 0.8);
        }
        // кристалл башни: пульс и иногда луч в небо
        if let Some((cx, cy)) = self.crystal {
            let sx = cx - cam;
            let p = 0.6 + 0.4 * (t * 2.0).sin();
            if let Some(i) = g.at(sx, cy) {
                g.fg[i] = rgb(0.75, 0.55, 1.0) * (0.7 + 0.3 * p);
                self.e[i] += rgb(0.6, 0.35, 1.0) * (1.5 * p);
            }
            if self.beam > 0.0 {
                let k = (self.beam / 2.5).min(1.0) * (1.0 - (1.0 - self.beam / 2.5).powi(4));
                for y in 0..cy {
                    if let Some(i) = g.at(sx, y) {
                        let f = k * (0.4 + 0.6 * (y as f32 / cy as f32));
                        g.bg[i] += rgb(0.35, 0.2, 0.6) * (f * 0.5);
                        self.e[i] += rgb(0.5, 0.3, 1.0) * (f * 0.5);
                        if g.ch[i] == 0 && unit(hash3(y, (t * 20.0) as i32, 9)) < 0.3 {
                            g.ch[i] = gi('|');
                            g.fg[i] = rgb(0.7, 0.55, 1.0) * f;
                        }
                    }
                }
            }
        }

        // туман (курсор его разгоняет)
        let fs = (t * 2.2).max(0.0) as usize;
        let fogc = rgb(0.10, 0.10, 0.14) + moon * 0.06;
        let (tilde, minus) = (gi('~'), gi('-'));
        for y in (hf * 0.4) as usize..h {
            let band = self.fog_band[y];
            if band < 0.02 {
                continue;
            }
            for x in 0..w {
                let ci = y * self.cloud_w + (x + fs) % self.cloud_w;
                let mut f = ((self.fog[ci] - 0.35) * 2.2).clamp(0.0, 1.0) * band;
                if let Some((mx, my)) = self.mouse {
                    let dm = ((x as f32 - mx) * 0.5).powi(2) + (y as f32 - my).powi(2);
                    f *= 1.0 - (-dm / (hf * 0.12).powi(2)).exp();
                }
                if f <= 0.0 {
                    continue;
                }
                let i = y * w + x;
                g.bg[i] = g.bg[i].lerp(fogc, f * 0.8);
                g.fg[i] = g.fg[i].lerp(fogc, f * 0.7);
                if f > 0.3 && g.ch[i] == 0 && self.fog_sp[ci] < f * 0.35 {
                    g.ch[i] = if f > 0.55 { tilde } else { minus };
                    g.fg[i] = fogc * 1.6;
                }
            }
        }

        // дорога
        let ry = self.road;
        if ry >= 0 && (ry as usize) < h {
            for x in 0..w {
                let i = ry as usize * w + x;
                g.bg[i] = g.bg[i].lerp(rgb(0.06, 0.05, 0.045), 0.7);
                let hh = hash3(x as i32 + cam, ry, 81);
                if hh % 9 == 0 && g.ch[i] == 0 {
                    g.ch[i] = gi(['.', ',', '_'][(hh / 9 % 3) as usize]);
                    g.fg[i] = rgb(0.14, 0.11, 0.09);
                }
            }
        }

        // каменный круг: руны кружат над камнями
        if let Some((cx, cy)) = self.circle {
            let sx = (cx - cam) as f32;
            let pulse = 0.6 + 0.4 * (t * 0.8).sin();
            let runes: Vec<u32> = "◊+×†◊∩+◊".chars().map(gi).collect();
            for k in 0..runes.len() {
                let an = t * 0.4 + k as f32 / runes.len() as f32 * TAU;
                let x = sx + an.cos() * 10.0;
                let y = cy as f32 - 3.5 + an.sin() * 1.3 + (t * 1.5 + k as f32).sin() * 0.4;
                if let Some(i) = g.at(x as i32, y as i32) {
                    let back_side = an.sin() < 0.0;
                    let k2 = pulse * if back_side { 0.5 } else { 1.0 };
                    g.ch[i] = runes[k];
                    g.fg[i] = rgb(0.7, 0.45, 1.0) * k2;
                    self.e[i] += rgb(0.45, 0.2, 0.9) * (k2 * 0.7);
                }
            }
        }

        // дым, руны, кости — символами на основном слое
        for p in &self.parts {
            let k = (p.life / p.max).clamp(0.0, 1.0);
            let (c, col, em) = match p.kind {
                PK::Smoke => (if k > 0.6 { '~' } else if k > 0.3 { '\'' } else { '.' }, rgb(0.22, 0.2, 0.24) * (0.4 + 0.6 * k), Rgb::BLACK),
                PK::Rune => ('◊', p.col * k, p.col * (k * 0.6)),
                PK::Bone => (if k > 0.5 { ',' } else { '.' }, p.col * (0.3 + 0.7 * k), Rgb::BLACK),
                _ => continue,
            };
            let Some(i) = g.at(self.sx(p.x), p.y as i32) else { continue };
            g.ch[i] = gi(c);
            g.fg[i] = col;
            self.e[i] += em;
        }

        // кладбище, каменный круг, дальняя трава
        self.front.compose(g);
        self.grass_base(g, t, moon);

        // молнии
        for (cells, age) in &self.bolts {
            let age = *age;
            let vis = age < 0.08 || (0.14..0.22).contains(&age) || (0.3..0.55).contains(&age);
            if !vis {
                continue;
            }
            let k = if age < 0.3 { 1.0 } else { (0.55 - age) / 0.25 };
            for &(x, y, c, wgt) in cells {
                if let Some(i) = g.at(x - cam, y) {
                    g.ch[i] = c;
                    g.fg[i] = rgb(0.9, 0.85, 1.0) * (k * (0.6 + 0.4 * wgt));
                    self.e[i] += rgb(0.7, 0.6, 1.2) * (k * wgt * 1.5);
                }
            }
        }
    }

    /// Ветер + курсор + ударная волна → наклон травинки (x, y — в клетках основного слоя).
    fn bend_at(&self, wxf: f32, x: f32, y: f32, depth: f32, tipk: f32, jit: f32, t: f32) -> f32 {
        let wind = self.wind_now;
        let wk = 0.6 + 0.5 * wind.abs();
        let gust = 0.6 + 0.4 * (t * 0.37).sin() * (t * 0.11 + 1.0).sin();
        let wave = (0.55 * (wxf * 0.09 - t * 2.1 * wk).sin() + 0.35 * (wxf * 0.031 - t * 0.9 * wk + 1.3).sin()) * gust * wk
            + wind * 0.35;
        let mut bend = wave * (0.35 + 0.7 * depth) * (1.0 + 0.9 * tipk) + jit;
        if let Some((mx, my)) = self.mouse {
            let r = self.h as f32 * 0.14;
            let dx = x - mx;
            let d2 = (dx * 0.5).powi(2) + (y - my).powi(2);
            bend += (dx / 3.0).tanh() * (-d2 / (r * r)).exp() * 1.5;
        }
        if let Some((bx, by, age)) = self.blast {
            let dx = x - bx;
            let d = ((dx * 0.5).powi(2) + (y - by).powi(2)).sqrt();
            let ring = (-((d - age * 60.0) / 4.0).powi(2)).exp() * (1.0 - age * 1.5).max(0.0);
            bend += dx.signum() * ring * 3.0;
        }
        bend
    }

    /// Дальняя трава — точками Брайля (2×4 точки в клетке): мелкая текстура луга.
    fn grass_base(&mut self, g: &mut Grid, t: f32, moon: Rgb) {
        let (w, h, cam, gtop) = (self.w, self.h, self.cam, self.gtop);
        let base_c = rgb(0.02, 0.10, 0.05);
        let tip_c = rgb(0.09, 0.28, 0.13) + moon * 0.10;
        let ymin = self.gtip.iter().copied().min().unwrap_or(gtop).max(0) as usize;
        let ylim = h;
        let near_rows = h - (h / 9).max(3);
        let (us, bs, fs, bar, ap, co) = (gi('_'), gi('\\'), gi('/'), gi('|'), gi('\''), gi(','));
        for y in ymin..ylim {
            let depth = ((y as i32 - gtop) as f32 / (h as i32 - gtop).max(1) as f32).clamp(0.0, 1.0);
            for x in 0..w {
                if (y as i32) < self.gtip[x] {
                    continue;
                }
                let i = y * w + x;
                if self.front_occ[i] {
                    continue;
                }
                let wx = x as i32 + cam;
                let tipk = ((self.gbase[x] - y as i32) as f32 / 4.0).clamp(0.0, 1.0);
                let bend = self.bend_at(wx as f32, x as f32, y as f32, depth, tipk, self.jit[i], t);
                let k = ((self.gbase[x] + 3 - y as i32) as f32 / 5.0).clamp(0.0, 1.0);
                let col = base_c.lerp(tip_c, k) * (self.gshade[i] * (1.0 - 0.4 * depth));
                if y >= near_rows {
                    // ближние ряды — обычные стебли (крупнее точек)
                    let j = self.jit[i];
                    g.ch[i] = if bend.abs() > 1.75 {
                        us
                    } else if bend < -0.45 {
                        bs
                    } else if bend > 0.45 {
                        fs
                    } else if j > 0.2 {
                        ap
                    } else if j < -0.25 {
                        co
                    } else {
                        bar
                    };
                    g.fg[i] = col * 0.8;
                    g.bg[i] = rgb(0.01, 0.02, 0.015) * (1.0 + depth);
                    continue;
                }
                let hh = hash3(wx, y as i32, 57);
                let top = y as i32 == self.gtip[x];
                let mut bits = 0u8;
                for col in 0..2u32 {
                    let hgt = if top { 1 + (hh >> (col * 3)) % 4 } else { 4 };
                    for r in (4 - hgt)..4 {
                        if (hh >> (8 + col * 4 + r)) & 3 != 0 {
                            bits |= braille_bit(col, r);
                        }
                    }
                }
                // наклон: верхние точки сдвигаются по ветру
                let rows = if bend.abs() > 1.2 { 3 } else if bend.abs() > 0.45 { 2 } else { 0 };
                for r in 0..rows {
                    let (from, to) = if bend > 0.0 { (0, 1) } else { (1, 0) };
                    if bits & braille_bit(from, r) != 0 {
                        bits &= !braille_bit(from, r);
                        bits |= braille_bit(to, r);
                    }
                }
                if bits == 0 {
                    continue;
                }
                g.ch[i] = braille(bits);
                g.fg[i] = col;
                if y as i32 > self.gbase[x] {
                    g.bg[i] = rgb(0.01, 0.02, 0.015) * (1.0 + depth);
                }
            }
        }
        let star = gi('*');
        for &i in &self.flowers {
            if i / w < ylim {
                g.ch[i] = star;
                g.fg[i] = rgb(0.55, 0.05, 0.15);
            }
        }
        let o = gi('o');
        for &(i, ph) in &self.shrooms {
            if i / w < ylim {
                let p = 0.5 + 0.5 * (t * 1.5 + ph).sin();
                g.ch[i] = o;
                g.fg[i] = rgb(0.2, 0.8, 0.9) * (0.4 + 0.6 * p);
                self.e[i] += rgb(0.1, 0.45, 0.55) * p;
            }
        }
    }

    /// Персонажи и дракон — пиксель-арт на пиксельном слое: из файлов
    /// Aseprite (assets/sprites), а если файла нет — риг из кода.
    fn draw_units(&mut self, pix: &mut Pixels, t: f32) {
        let c0 = self.cells[L_BASE];
        let ps = pix.size;
        let cam = self.cam as f32;
        let moon = MOONS[self.moon_i];
        let flash = Rgb::splat(0.6) * self.flash;
        let road_px = ((self.road + 1) as f32 * c0.1 / ps).floor() as i32 - 1;
        for u in &self.units {
            let fx = ((u.x - cam + 0.5) * c0.0 / ps).round() as i32;
            let fy = if u.airborne { ((u.y + 1.0) * c0.1 / ps).floor() as i32 - 1 } else { road_px };
            let ghost = u.kind == Kind::Stag;
            // освещение: луна + фонарь курсора
            let mut light = 0.8;
            if let Some((mx, my)) = self.mouse {
                let dm = ((u.x - cam - mx) * 0.5).powi(2) + (u.y - 1.0 - my).powi(2);
                let rr = (self.h as f32 * 0.2).max(6.0);
                light += 1.4 * (-dm / (rr * rr)).exp();
            }
            let tint = flash + if u.hurt > 0.0 { Rgb::splat(0.5) } else { moon * 0.04 };
            let mut alpha = match u.dead {
                Some(d) => (1.0 - (d - 4.0) / 3.0).clamp(0.0, 1.0),
                None => 1.0,
            };
            if ghost {
                alpha *= 0.55 + 0.25 * (t * 1.3 + u.phase).sin();
            }
            let glow = if u.kind == Kind::Skeleton { u.pal.eye } else { u.pal.glow };

            if let Some(sh) = self.lib.get(unit_sheet(u.kind)) {
                if let Some(fi) = pick_frame(sh, u, t) {
                    sh.draw(fi, pix, fx, fy, u.dir < 0, light, tint, alpha, u.pal.cape, glow, ghost);
                    continue;
                }
            }

            let mut s = Spr::new(48, 40, 24.0, 32.0, u.dir < 0);
            let a = Anim {
                walk: u.step * 1.2 + u.phase,
                moving: u.walking,
                attack: (u.attack > 0.0).then(|| 1.0 - u.attack / 0.35),
                cast: (u.cast > 0.0).then(|| 1.0 - u.cast / 0.6),
                airborne: u.airborne,
                t,
                wind: self.wind_now,
                seed: u.phase,
            };
            match u.dead {
                Some(d) => {
                    if u.kind != Kind::Skeleton || d <= 0.15 {
                        s.set_tilt(rig::fall_tilt(d), (0.0, 0.0));
                    }
                }
                None if u.airborne => {
                    let spin = (u.vx * 0.04).clamp(-0.9, 0.9) * if u.dir < 0 { -1.0 } else { 1.0 };
                    s.set_tilt(spin, (0.0, -7.0));
                }
                None => {}
            }
            if u.kind == Kind::Skeleton && u.dead.is_some_and(|d| d > 0.15) {
                rig::bones(&mut s, &u.pal, u.phase);
            } else {
                match u.kind {
                    Kind::Knight => rig::knight(&mut s, &u.pal, &a),
                    Kind::Mage => rig::mage(&mut s, &u.pal, &a, false),
                    Kind::Necro => rig::mage(&mut s, &u.pal, &a, true),
                    Kind::Skeleton => rig::skeleton(&mut s, &u.pal, &a),
                    Kind::Lantern => rig::villager(&mut s, &u.pal, &a),
                    Kind::Stag => rig::stag(&mut s, &u.pal, &a),
                }
            }
            if !ghost {
                s.outline();
            }
            s.blit(pix, fx, fy, light, tint, alpha, ghost);
        }
        if let Some(d) = &self.dragon {
            let fx = ((d.x - cam + 0.5) * c0.0 / ps).round() as i32;
            let fy = ((d.y + 2.0) * c0.1 / ps).round() as i32;
            let breathing = d.breath > 0.0;
            if let Some(sh) = self.lib.get("dragon") {
                let fi = sh.at_time(if breathing { "breath" } else { "fly" }, t, true).or_else(|| sh.at_time("fly", t, true));
                if let Some(fi) = fi {
                    sh.draw(fi, pix, fx, fy, d.dir < 0, 1.0, flash, 1.0, Rgb::BLACK, rgb(1.0, 0.35, 0.1), false);
                    return;
                }
            }
            let mut s = Spr::new(72, 56, 36.0, 30.0, d.dir < 0);
            let a = Anim { t, ..Default::default() };
            rig::dragon(&mut s, &a, moon, breathing);
            s.outline();
            s.blit(pix, fx, fy, 1.0, flash, 1.0, false);
        }
    }

    /// Пиксельный слой: всё мелкое и светящееся.
    fn draw_pixels(&mut self, pix: &mut Pixels, t: f32) {
        let c0 = self.cells[L_BASE];
        let s = pix.size;
        let cam = self.cam as f32;
        let to = |wx: f32, y: f32| ((wx - cam + 0.5) * c0.0 / s, (y + 0.5) * c0.1 / s);
        let white = Rgb::splat(1.0);
        for p in &self.projs {
            let (px, py) = to(p.x, p.y);
            pix.glow(px, py, 7.0, p.col * 0.35);
            pix.glow(px, py, 2.5, p.col * 1.1 + white * 0.4);
        }
        for p in &self.parts {
            let k = (p.life / p.max).clamp(0.0, 1.0);
            let (px, py) = to(p.x, p.y);
            match p.kind {
                PK::Spark => {
                    pix.add(px as i32, py as i32, p.col * (1.3 * k));
                    pix.glow(px, py, 1.8, p.col * (0.4 * k));
                }
                PK::Magic => pix.glow(px, py, 2.2, p.col * (0.9 * k)),
                PK::Fire => {
                    let c = rgb(1.0, 0.55, 0.15).lerp(rgb(0.8, 0.15, 0.05), 1.0 - k);
                    pix.glow(px, py, 2.0 + 1.5 * k, c * k);
                }
                PK::Soul => {
                    pix.glow(px, py, 4.0, p.col * (0.35 * k));
                    pix.glow(px, py, 1.5, p.col * (0.8 * k));
                }
                _ => {}
            }
        }
        for f in &self.flies {
            let blink = ((t * 2.5 + f.ph * 7.0).sin() * 1.5 + 0.6).clamp(0.0, 1.0);
            if blink <= 0.02 {
                continue;
            }
            let (px, py) = to(f.x, f.y);
            let col = if f.wisp { rgb(0.4, 0.7, 1.0) } else { rgb(0.85, 1.0, 0.35) };
            pix.glow(px, py, if f.wisp { 6.0 } else { 4.0 }, col * (0.35 * blink));
            pix.add(px as i32, py as i32, col * blink);
        }
        for m in &self.meteors {
            let k = (m.life / 0.8).clamp(0.0, 1.0);
            let (hx, hy) = to(m.x, m.y);
            let (tx, ty) = to(m.x - m.vx * 0.12, m.y - m.vy * 0.12);
            pix.line(tx, ty, hx, hy, Rgb::BLACK, rgb(0.8, 0.85, 1.0) * k);
            pix.glow(hx, hy, 2.0, white * (0.6 * k));
        }
        if self.rain {
            let slant = self.wind_now * 0.3;
            for &(x, y, z) in &self.drops {
                let (px, py) = ((x + 0.5) * c0.0 / s, (y + 0.5) * c0.1 / s);
                let len = 3.0 + 5.0 * z;
                pix.line(px - slant * len, py - len, px, py, Rgb::BLACK, rgb(0.35, 0.42, 0.6) * (0.3 + 0.5 * z));
            }
        }
        // фонарь у курсора — живой огонёк
        if let Some((mx, my)) = self.mouse {
            let fl = 0.85 + 0.15 * (t * 17.0).sin() * (t * 7.7).sin();
            let (px, py) = ((mx + 0.5) * c0.0 / s, (my + 0.5) * c0.1 / s);
            pix.glow(px, py, 9.0, rgb(1.0, 0.55, 0.2) * (0.35 * fl));
            pix.glow(px, py, 2.5, rgb(1.0, 0.85, 0.55) * fl);
        }
    }

    /// Свет фонаря на любом слое (cell — размер клетки слоя в пикселях).
    fn light(&self, g: &mut Grid, cell: (f32, f32), t: f32) {
        let Some((mx, my)) = self.mouse else { return };
        let c0 = self.cells[L_BASE];
        let (rx, ry) = (cell.0 / c0.0, cell.1 / c0.1);
        let fl = 0.9 + 0.1 * (t * 17.0).sin() * (t * 7.7).sin();
        let warm = rgb(1.0, 0.62, 0.28);
        let rr = (self.h as f32 * 0.2).max(6.0);
        let y0 = ((my - 3.0 * rr) / ry).max(0.0) as usize;
        let y1 = (((my + 3.0 * rr) / ry).max(0.0) as usize + 1).min(g.h);
        let x0 = ((mx - 6.0 * rr) / rx).max(0.0) as usize;
        let x1 = (((mx + 6.0 * rr) / rx).max(0.0) as usize + 1).min(g.w);
        for y in y0..y1 {
            for x in x0..x1 {
                let (bx, by) = ((x as f32 + 0.5) * rx, (y as f32 + 0.5) * ry);
                let dm = ((bx - mx) * 0.5).powi(2) + (by - my).powi(2);
                let l = (-dm / (rr * rr)).exp() * fl;
                let i = y * g.w + x;
                if g.ch[i] != 0 {
                    let f = g.fg[i];
                    g.fg[i] = f + (f * 2.2 + warm * 0.35) * l;
                }
                if g.ba[i] > 0.0 {
                    let b = g.bg[i];
                    g.bg[i] = b + warm * (l * 0.12) + b * (l * 1.5);
                }
            }
        }
    }

    /// Свет фонаря, свечение (bloom) и вспышка молнии.
    fn finish(&mut self, base: &mut Grid, pix: &mut Pixels, t: f32, dt: f32) {
        let (w, h) = (self.w, self.h);
        self.light(base, self.cells[L_BASE], t);
        fx::bloom(&self.e, w, h, 2 + w / 70, 1 + h / 45, &mut self.tmp, &mut self.bl);
        for i in 0..w * h {
            let b = self.bl[i];
            base.bg[i] += b * 0.8;
            base.fg[i] += b * 0.5;
        }
        if self.flash > 0.0 {
            let fc = rgb(0.55, 0.55, 0.8) * self.flash;
            for i in 0..w * h {
                base.bg[i] += fc * 0.5;
                if base.ch[i] != 0 {
                    base.fg[i] += fc * 0.8;
                }
            }
            for i in 0..pix.w * pix.h {
                if pix.a[i] > 0.0 {
                    pix.rgb[i] += fc * (0.3 * pix.a[i]);
                }
            }
        }
        self.flash = (self.flash - dt * 2.2).max(0.0);
    }
}

fn unit_sheet(k: Kind) -> &'static str {
    match k {
        Kind::Knight => "knight",
        Kind::Mage => "mage",
        Kind::Necro => "necro",
        Kind::Skeleton => "skeleton",
        Kind::Lantern => "villager",
        Kind::Stag => "stag",
    }
}

/// Какой кадр из файла Aseprite показать для состояния персонажа.
fn pick_frame(sh: &Sheet, u: &Unit, t: f32) -> Option<usize> {
    if let Some(d) = u.dead {
        if d < sh.len_secs("fall").unwrap_or(0.0) {
            return sh.at_time("fall", d, false);
        }
        return sh.at_progress("dead", 0.0).or_else(|| sh.at_progress("fall", 1.0)).or_else(|| sh.at_progress("idle", 0.0));
    }
    if u.airborne {
        if let Some(f) = sh.at_time("fly", t + u.phase, true) {
            return Some(f);
        }
    }
    if u.attack > 0.0 {
        if let Some(f) = sh.at_progress("attack", 1.0 - u.attack / 0.35) {
            return Some(f);
        }
    }
    if u.cast > 0.0 {
        if let Some(f) = sh.at_progress("cast", 1.0 - u.cast / 0.6) {
            return Some(f);
        }
    }
    if u.walking {
        if let Some(f) = sh.at_progress("walk", ((u.step * 1.2 + u.phase) / TAU).rem_euclid(1.0)) {
            return Some(f);
        }
    }
    sh.at_time("idle", t + u.phase, true)
        .or_else(|| sh.at_progress("walk", 0.0))
        .or_else(|| sh.at_progress("default", 0.0))
}

fn hash32_(x: u32) -> u32 {
    crate::noise::hash32(x)
}

impl Scene for Fantasy {
    fn name(&self) -> &'static str {
        "dark fantasy"
    }

    fn help(&self) -> &'static [&'static str] {
        &[
            "мышь — фонарь: свет, туман тает, трава расступается, светлячки летят",
            "клик — молния (отбрасывает всех рядом)   колесо — ветер (замедляет)",
            "b — битва сейчас   d — дракон   m — луна   a — сияние   r — дождь",
        ]
    }

    fn layout(&self) -> Layout {
        Layout { scales: vec![1.0], pixel: Some((L_BASE, PIXEL)) }
    }

    fn frame(&mut self, c: &mut Canvas, cx: &Ctx) {
        if c.layers.is_empty() {
            return;
        }
        self.cells = vec![c.cells[L_BASE]];
        self.lib.poll();
        let (w, h) = (c.layers[L_BASE].w, c.layers[L_BASE].h);
        if (w, h) != (self.w, self.h) {
            self.resize(w, h);
        }
        if self.w < 8 || self.h < 12 {
            return;
        }
        let (t, dt) = (cx.t, cx.dt);
        let (wf, hf) = (self.w as f32, self.h as f32);

        for &k in &cx.input.keys {
            match k {
                'm' => self.moon_i = (self.moon_i + 1) % MOONS.len(),
                'r' => self.rain = !self.rain,
                'a' => self.aurora = !self.aurora,
                'b' => self.spawn_battle(),
                'd' => self.spawn_dragon(),
                _ => {}
            }
        }
        self.wind = (self.wind + cx.input.wheel * 0.25).clamp(-3.0, 3.0);
        let gust = 0.6 + 0.4 * (t * 0.37).sin() * (t * 0.11 + 1.0).sin();
        self.wind_now = self.wind * (0.7 + 0.5 * gust);
        self.mouse = match (cx.input.mouse, self.mouse) {
            (Some((x, y)), Some((sx, sy))) => {
                let a = (dt * 10.0).min(1.0);
                Some((sx + (x - sx) * a, sy + (y - sy) * a))
            }
            (m, _) => m,
        };
        for &(x, y) in &cx.input.clicks {
            self.strike(x as i32, y as i32, true);
        }

        // таймеры событий
        if dt > 0.0 {
            self.next_traveler -= dt;
            if self.next_traveler <= 0.0 {
                self.next_traveler = self.rng.range(5.0, 12.0) * (200.0 / wf.max(60.0)).clamp(0.4, 1.5);
                self.spawn_traveler();
            }
            self.next_battle -= dt;
            if self.next_battle <= 0.0 {
                self.next_battle = self.rng.range(40.0, 75.0);
                self.spawn_battle();
            }
            self.next_dragon -= dt;
            if self.next_dragon <= 0.0 && self.dragon.is_none() {
                self.next_dragon = self.rng.range(50.0, 100.0);
                self.spawn_dragon();
            }
            self.next_storm -= dt;
            if self.next_storm <= 0.0 {
                self.next_storm = self.rng.range(10.0, 25.0);
                if self.rng.chance(0.5) {
                    let x = self.rng.irange(0, self.w as i32);
                    let y = ridge_at(x + self.cam, hf) as i32;
                    self.strike(x, y, false);
                } else {
                    self.flash = self.flash.max(0.3);
                }
            }
            self.next_meteor -= dt;
            if self.next_meteor <= 0.0 {
                self.next_meteor = self.rng.range(7.0, 20.0);
                let dir = if self.rng.chance(0.5) { 1.0 } else { -1.0 };
                self.meteors.push(Meteor {
                    x: self.cam as f32 + self.rng.range(0.1, 0.9) * wf,
                    y: self.rng.range(0.0, hf * 0.2),
                    vx: dir * self.rng.range(40.0, 70.0),
                    vy: self.rng.range(10.0, 20.0),
                    life: 0.8,
                });
            }
            self.next_beam -= dt;
            if self.next_beam <= 0.0 {
                self.next_beam = self.rng.range(15.0, 35.0);
                self.beam = 2.5;
            }
            self.beam = (self.beam - dt).max(0.0);
        }

        self.update_units(t, dt);
        self.update_projs(dt);

        // дым из труб, руны из круга, огонь дракона
        for k in 0..self.chimneys.len() {
            if self.rng.chance(dt * 2.5) {
                let (x, y) = self.chimneys[k];
                let life = self.rng.range(2.0, 3.5);
                let vx = self.rng.range(-0.5, 0.5);
                self.parts.push(Part { x: x as f32, y: y as f32, vx, vy: -2.0, life, max: life, kind: PK::Smoke, col: Rgb::BLACK });
            }
        }
        if let Some((cx_, cy)) = self.circle {
            if self.rng.chance(dt * 1.5) {
                let x = cx_ as f32 + self.rng.range(-8.0, 8.0);
                let life = self.rng.range(1.5, 3.0);
                self.parts.push(Part { x, y: cy as f32 - 1.0, vx: 0.0, vy: -2.5, life, max: life, kind: PK::Rune, col: rgb(0.6, 0.35, 1.0) });
            }
        }
        let (el, er) = self.edges();
        if let Some(d) = self.dragon.as_mut() {
            d.x += d.dir as f32 * 17.0 * dt;
            d.y += (t * 1.3).sin() * 1.5 * dt;
            if d.breath <= 0.0 && self.rng.chance(dt * 0.35) {
                d.breath = 1.2;
            }
            d.breath -= dt;
            let (hx, hy, dir, breathing) = (d.x + d.dir as f32 * 4.0, d.y + 2.0, d.dir, d.breath > 0.0);
            if (dir > 0 && d.x > er + 20.0) || (dir < 0 && d.x < el - 20.0) {
                self.dragon = None;
            }
            if breathing {
                for _ in 0..3 {
                    let life = self.rng.range(0.4, 0.8);
                    let vx = dir as f32 * self.rng.range(14.0, 24.0);
                    let vy = self.rng.range(1.0, 6.0);
                    self.parts.push(Part { x: hx, y: hy, vx, vy, life, max: life, kind: PK::Fire, col: Rgb::BLACK });
                }
            }
        }
        self.update_parts(t, dt);
        for m in self.meteors.iter_mut() {
            m.x += m.vx * dt;
            m.y += m.vy * dt;
            m.life -= dt;
        }
        self.meteors.retain(|m| m.life > 0.0);

        // летучие мыши
        for b in self.bats.iter_mut() {
            b.x += b.v * dt;
            if b.x > wf + 10.0 {
                b.x = -self.rng.range(10.0, wf);
                b.y = self.rng.range(hf * 0.08, hf * 0.4);
            }
        }
        // светлячки: кружат вокруг фонаря
        let mouse_w = self.mouse.map(|(x, y)| (x + self.cam as f32, y));
        for f in self.flies.iter_mut() {
            let mut ax = (t * 0.7 + f.ph).sin() * 6.0 + (t * 1.9 + f.ph * 3.0).sin() * 3.0;
            let mut ay = (t * 0.6 + f.ph * 1.7).cos() * 3.0 + (t * 2.3 + f.ph).sin() * 1.5;
            if let Some((mx, my)) = mouse_w {
                let (dx, dy) = (mx - f.x, my - f.y);
                let d = ((dx * 0.5).powi(2) + dy * dy).sqrt() + 1e-3;
                if d < hf * 0.45 {
                    let orb = hf * 0.06 + (f.ph % 1.0) * hf * 0.08;
                    let pull = (d - orb) / d * 9.0;
                    ax += dx * pull * 0.5 - dy * 3.0 / d * 6.0;
                    ay += dy * pull + dx * 0.5 / d * 4.0;
                }
            }
            ax += self.wind_now * 2.0;
            f.vx = f.vx * (1.0 - dt * 1.8) + ax * dt;
            f.vy = f.vy * (1.0 - dt * 1.8) + ay * dt;
            f.x += f.vx * dt * 3.0;
            f.y = (f.y + f.vy * dt * 3.0).clamp(hf * 0.3, hf - 1.0);
            let (l, r) = (self.cam as f32, (self.cam + self.w as i32) as f32);
            if f.x < l {
                f.x += r - l;
            } else if f.x >= r {
                f.x -= r - l;
            }
        }
        if self.rain {
            for d in self.drops.iter_mut() {
                let vy = 30.0 + 40.0 * d.2;
                d.1 += vy * dt;
                d.0 += self.wind_now * 0.3 * vy * dt;
                if d.1 >= hf {
                    d.1 -= hf;
                }
                d.0 = d.0.rem_euclid(wf);
            }
        }
        for b in self.bolts.iter_mut() {
            b.1 += dt;
        }
        self.bolts.retain(|b| b.1 < 0.55);
        if let Some((x, y, age)) = self.blast {
            self.blast = if age < 0.8 { Some((x, y, age + dt)) } else { None };
        }

        let base = &mut c.layers[L_BASE];
        self.draw_base(base, t);
        self.draw_units(&mut c.pix, t);
        self.draw_pixels(&mut c.pix, t);
        self.finish(base, &mut c.pix, t, dt);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Input;

    fn canvas() -> Canvas {
        let mut c = Canvas::new();
        for (w, h) in [(200, 55), (200, 55)] {
            let mut g = Grid::new();
            g.resize(w, h);
            c.layers.push(g);
        }
        c.cells = vec![(8.0, 17.0), (8.0, 17.0)];
        c.pix.resize(400, 235, 4.0);
        c
    }

    fn run(sc: &mut Fantasy, g: &mut Canvas, inp: &Input, frames: usize, t0: f32) -> f32 {
        let mut t = t0;
        for _ in 0..frames {
            t += 1.0 / 30.0;
            sc.frame(g, &Ctx { t, dt: 1.0 / 30.0, input: inp });
        }
        t
    }

    fn setup() -> (Fantasy, Canvas) {
        let mut g = canvas();
        let mut sc = Fantasy::new();
        sc.next_traveler = 1e9;
        sc.next_battle = 1e9;
        sc.next_dragon = 1e9;
        sc.next_storm = 1e9;
        sc.frame(&mut g, &Ctx { t: 0.0, dt: 0.0, input: &Input::default() });
        (sc, g)
    }

    #[test]
    fn lightning_knocks_units_away() {
        let (mut sc, mut g) = setup();
        sc.spawn_unit(Kind::Knight, 5.0, 1);
        sc.spawn_unit(Kind::Skeleton, -5.0, -1);
        let mut inp = Input::default();
        // клик ровно между ними, на уровне дороги
        let sx = (0 - sc.cam) as f32;
        inp.clicks.push((sx, sc.road as f32));
        let t = run(&mut sc, &mut g, &inp, 1, 0.0);
        assert!(sc.units.iter().all(|u| u.airborne), "оба должны взлететь");
        let inp = Input::default();
        run(&mut sc, &mut g, &inp, 30, t);
        let k = sc.units.iter().find(|u| u.kind == Kind::Knight).unwrap();
        let s = sc.units.iter().find(|u| u.kind == Kind::Skeleton).unwrap();
        assert!(k.x > 12.0, "рыцаря отбросило вправо: {}", k.x);
        assert!(s.x < -12.0, "скелета отбросило влево: {}", s.x);
    }

    #[test]
    fn wind_slows_walkers() {
        let dist = |wind: f32| {
            let (mut sc, mut g) = setup();
            sc.wind = wind;
            sc.spawn_unit(Kind::Lantern, 0.0, 1);
            run(&mut sc, &mut g, &Input::default(), 90, 0.0);
            sc.units[0].x
        };
        let calm = dist(0.0);
        let against = dist(-3.0);
        let along = dist(3.0);
        assert!(against < calm * 0.6, "против ветра: {against} vs {calm}");
        assert!(along < calm, "ветер мешает всем: {along} vs {calm}");
    }

    #[test]
    fn battle_resolves() {
        let (mut sc, mut g) = setup();
        for i in 0..3 {
            sc.spawn_unit(Kind::Knight, -20.0 - i as f32 * 3.0, 1);
            sc.spawn_unit(Kind::Skeleton, 20.0 + i as f32 * 3.0, -1);
        }
        sc.spawn_unit(Kind::Mage, -35.0, 1);
        run(&mut sc, &mut g, &Input::default(), 30 * 40, 0.0);
        let dead = sc.units.iter().filter(|u| u.dead.is_some()).count();
        let gone = 7 - sc.units.len();
        assert!(dead + gone >= 3, "за 40 с кто-то должен пасть: dead={dead} gone={gone}");
    }

    #[test]
    fn sprites_parse() {
        let a = assets();
        for n in ["cottage", "cottage2", "tower", "cross", "tomb", "stone"] {
            let f = a.get(n).frame(1, 0);
            assert!(!f.cells.is_empty(), "{n} пустой");
            let l = a.get(n).frame(-1, 0);
            assert_eq!(f.cells.len(), l.cells.len());
        }
    }
}
