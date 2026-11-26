//! Спрайты персонажей из файлов Aseprite (`assets/sprites/*.aseprite`).
//!
//! * `asciiscape export-sprites` — выгрузить текущие риги (rig.rs) в файлы
//!   Aseprite: слои, теги анимаций, длительности кадров, точка опоры.
//! * Движок читает эти файлы при запуске и **перезагружает на лету**, как
//!   только файл сохранён в Aseprite. Нет файла — рисуется риг из кода.
//!
//! Соглашения (описаны и в assets/sprites/README.md):
//! * слой с «cape», «tint» или «плащ» в имени — в оттенках серого, красится
//!   в цвет плаща конкретного персонажа (у рыцарей разные цвета);
//! * слой с «glow» или «свет» — светится (цвет магии / глаз / фонаря);
//! * остальные слои — как нарисованы; скрытые слои не используются;
//! * срез (slice) «origin» — точка между ступнями; без него — низ по центру;
//! * теги: idle, walk, attack, cast, fly, fall, dead (у дракона — fly, breath).

use std::collections::HashMap;
use std::f32::consts::{PI, TAU};
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

use super::rig::{self, Anim, Look, Spr};
use crate::ase::{self, Rgba};
use crate::color::{rgb, Rgb};
use crate::grid::Pixels;

const ROLE_BODY: u8 = 0;
const ROLE_TINT: u8 = 1;
const ROLE_GLOW: u8 = 2;

fn layer_role(name: &str) -> u8 {
    let n = name.to_lowercase();
    if n.contains("cape") || n.contains("tint") || n.contains("плащ") {
        ROLE_TINT
    } else if n.contains("glow") || n.contains("свет") {
        ROLE_GLOW
    } else {
        ROLE_BODY
    }
}

pub struct FrameImg {
    px: Vec<Rgba>,
    role: Vec<u8>,
}

pub struct Sheet {
    w: u32,
    h: u32,
    ox: i32,
    oy: i32,
    frames: Vec<FrameImg>,
    durations: Vec<f32>,
    tags: Vec<(String, usize, usize)>,
}

impl Sheet {
    pub fn from_ase(a: &ase::Ase) -> Sheet {
        let (w, h) = (a.w, a.h);
        let n = (w * h) as usize;
        let roles: Vec<u8> = a.layers.iter().map(|l| layer_role(&l.name)).collect();
        let mut frames = Vec::new();
        let mut durations = Vec::new();
        for f in &a.frames {
            let mut px = vec![[0u8; 4]; n];
            let mut role = vec![ROLE_BODY; n];
            let mut cels: Vec<&ase::Cel> = f
                .cels
                .iter()
                .filter(|c| a.layers.get(c.layer).is_some_and(|l| l.visible && l.kind == 0))
                .collect();
            cels.sort_by_key(|c| c.layer);
            for c in cels {
                let r = roles[c.layer];
                for cy in 0..c.h as i32 {
                    for cx in 0..c.w as i32 {
                        let (x, y) = (c.x + cx, c.y + cy);
                        if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
                            continue;
                        }
                        let s = c.px[(cy as u32 * c.w + cx as u32) as usize];
                        let sa = s[3] as f32 / 255.0 * c.opacity as f32 / 255.0;
                        if sa <= 0.0 {
                            continue;
                        }
                        let i = (y as u32 * w + x as u32) as usize;
                        let d = px[i];
                        let da = d[3] as f32 / 255.0;
                        let oa = sa + da * (1.0 - sa);
                        let mut out = [0u8; 4];
                        for k in 0..3 {
                            let v = (s[k] as f32 * sa + d[k] as f32 * da * (1.0 - sa)) / oa.max(1e-6);
                            out[k] = v.round().clamp(0.0, 255.0) as u8;
                        }
                        out[3] = (oa * 255.0).round() as u8;
                        px[i] = out;
                        if sa >= 0.5 {
                            role[i] = r;
                        }
                    }
                }
            }
            frames.push(FrameImg { px, role });
            durations.push(f.duration_ms.max(1) as f32 / 1000.0);
        }
        let (ox, oy) = a
            .slices
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case("origin"))
            .map(|s| (s.x, s.y))
            .unwrap_or((w as i32 / 2, h as i32 - 1));
        let mut tags: Vec<(String, usize, usize)> =
            a.tags.iter().map(|t| (t.name.to_lowercase(), t.from, t.to.min(frames.len().saturating_sub(1)))).collect();
        if tags.is_empty() && !frames.is_empty() {
            tags.push(("default".into(), 0, frames.len() - 1));
        }
        Sheet { w, h, ox, oy, frames, durations, tags }
    }

    pub fn tag(&self, name: &str) -> Option<(usize, usize)> {
        self.tags.iter().find(|t| t.0 == name).map(|t| (t.1, t.2))
    }

    /// Кадр по прогрессу 0..1 (удар, заклинание, фаза шага).
    pub fn at_progress(&self, name: &str, p: f32) -> Option<usize> {
        let (a, b) = self.tag(name)?;
        let n = b - a + 1;
        Some(a + ((p.clamp(0.0, 0.9999) * n as f32) as usize).min(n - 1))
    }

    /// Длительность тега, с.
    pub fn len_secs(&self, name: &str) -> Option<f32> {
        let (a, b) = self.tag(name)?;
        Some(self.durations[a..=b].iter().sum())
    }

    /// Кадр по времени с учётом длительностей кадров из Aseprite.
    pub fn at_time(&self, name: &str, t: f32, looped: bool) -> Option<usize> {
        let (a, b) = self.tag(name)?;
        let total: f32 = self.durations[a..=b].iter().sum();
        let mut t = if looped { t.rem_euclid(total) } else { t.min(total - 1e-4) };
        for i in a..=b {
            if t < self.durations[i] {
                return Some(i);
            }
            t -= self.durations[i];
        }
        Some(b)
    }

    /// Нарисовать кадр так, чтобы точка опоры попала в (fx, fy).
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&self, fi: usize, pix: &mut Pixels, fx: i32, fy: i32, flip: bool, light: f32, tint: Rgb, alpha: f32, cape: Rgb, glow: Rgb, ghost: bool) {
        let Some(f) = self.frames.get(fi) else { return };
        for y in 0..self.h as i32 {
            for x in 0..self.w as i32 {
                let i = (y as u32 * self.w + x as u32) as usize;
                let p = f.px[i];
                if p[3] == 0 {
                    continue;
                }
                let a = p[3] as f32 / 255.0 * alpha;
                let dx = x - self.ox;
                let (sx, sy) = (if flip { fx - dx } else { fx + dx }, fy + (y - self.oy));
                let c = rgb(p[0] as f32, p[1] as f32, p[2] as f32) * (1.0 / 255.0);
                match f.role[i] {
                    ROLE_GLOW => {
                        let v = c.max_c();
                        let g = glow * (v * a);
                        pix.add(sx, sy, g * 1.1 + Rgb::splat(0.15 * v * a));
                        pix.glow(sx as f32 + 0.5, sy as f32 + 0.5, 3.0, g * 0.10);
                    }
                    role => {
                        let base = if role == ROLE_TINT { cape * c.max_c() } else { c };
                        let col = base * light + tint;
                        if ghost {
                            pix.add(sx, sy, col * a);
                        } else {
                            pix.over(sx, sy, col, a);
                        }
                    }
                }
            }
        }
    }
}

// ─────────────────────────────── библиотека ──────────────────────────────

pub fn default_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("ASCIISCAPE_ASSETS") {
        return PathBuf::from(d).join("sprites");
    }
    let built = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/sprites");
    if built.is_dir() {
        return built;
    }
    PathBuf::from("assets/sprites")
}

pub struct Library {
    dir: PathBuf,
    sheets: HashMap<String, Sheet>,
    mtimes: HashMap<String, SystemTime>,
    next_check: Instant,
}

impl Library {
    pub fn load(dir: PathBuf) -> Library {
        let mut lib = Library { dir, sheets: HashMap::new(), mtimes: HashMap::new(), next_check: Instant::now() };
        lib.scan(false);
        lib
    }

    pub fn get(&self, name: &str) -> Option<&Sheet> {
        self.sheets.get(name)
    }

    pub fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.sheets.keys().cloned().collect();
        v.sort();
        v
    }

    pub fn tags(&self, name: &str) -> Vec<String> {
        self.sheets.get(name).map(|s| s.tags.iter().map(|t| t.0.clone()).collect()).unwrap_or_default()
    }

    /// Раз в секунду проверить, не сохранили ли файл в Aseprite.
    pub fn poll(&mut self) {
        if Instant::now() < self.next_check {
            return;
        }
        self.next_check = Instant::now() + std::time::Duration::from_secs(1);
        self.scan(true);
    }

    fn scan(&mut self, verbose: bool) {
        let Ok(rd) = std::fs::read_dir(&self.dir) else { return };
        for e in rd.flatten() {
            let path = e.path();
            let ext = path.extension().and_then(|x| x.to_str()).unwrap_or("").to_lowercase();
            if ext != "aseprite" && ext != "ase" {
                continue;
            }
            let Some(name) = path.file_stem().and_then(|s| s.to_str()).map(str::to_lowercase) else { continue };
            let Ok(mt) = e.metadata().and_then(|m| m.modified()) else { continue };
            if self.mtimes.get(&name) == Some(&mt) {
                continue;
            }
            match std::fs::read(&path).map_err(|e| e.to_string()).and_then(|d| ase::read(&d)) {
                Ok(a) => {
                    self.sheets.insert(name.clone(), Sheet::from_ase(&a));
                    self.mtimes.insert(name.clone(), mt);
                    if verbose {
                        eprintln!("asciiscape: перезагружен {}", path.display());
                    }
                }
                // файл могут как раз дописывать — попробуем на следующей проверке
                Err(err) => eprintln!("asciiscape: {}: {err}", path.display()),
            }
        }
    }
}

// ───────────────────────────── экспорт ригов ─────────────────────────────

/// Цвета-метки при экспорте: плащ (→ слой cape) и свечение (→ слой glow).
const MARK_CAPE: Rgb = rgb(1.0, 0.0, 1.0);
const MARK_GLOW: Rgb = rgb(0.0, 1.0, 0.0);

fn split(c: Rgb) -> (u8, Rgb) {
    if c.g < 0.03 && (c.r - c.b).abs() < 0.03 && c.r > 0.03 {
        (ROLE_TINT, Rgb::splat(c.r.min(1.0)))
    } else if c.g > c.r + 0.25 && c.g > c.b + 0.25 && (c.r - c.b).abs() < 0.05 {
        (ROLE_GLOW, Rgb::splat(c.g.min(1.0)))
    } else if c.r > 0.9 && (0.25..0.45).contains(&c.g) && c.b < 0.2 {
        // глаз дракона
        (ROLE_GLOW, Rgb::splat(1.0))
    } else {
        (ROLE_BODY, c)
    }
}

type Frames = Vec<(String, Vec<(Spr, u16)>)>;

fn to_ase(frames: &Frames, dims: (i32, i32, f32, f32)) -> ase::Ase {
    let (w, h, ox, oy) = dims;
    let layers = vec![
        ase::Layer { name: "cape (tint: красится в цвет плаща)".into(), visible: true, kind: 0 },
        ase::Layer { name: "body".into(), visible: true, kind: 0 },
        ase::Layer { name: "glow (светится)".into(), visible: true, kind: 0 },
    ];
    let mut out_frames = Vec::new();
    let mut tags = Vec::new();
    for (tag, list) in frames {
        let from = out_frames.len();
        for (s, ms) in list {
            let n = (w * h) as usize;
            let mut imgs = [vec![[0u8; 4]; n], vec![[0u8; 4]; n], vec![[0u8; 4]; n]];
            for y in 0..h {
                for x in 0..w {
                    if let Some(c) = s.pixel(x, y) {
                        let (role, c) = split(c);
                        let layer = match role {
                            ROLE_TINT => 0,
                            ROLE_BODY => 1,
                            _ => 2,
                        };
                        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                        imgs[layer][(y * w + x) as usize] = [q(c.r), q(c.g), q(c.b), 255];
                    }
                }
            }
            let mut cels = Vec::new();
            for (li, img) in imgs.iter().enumerate() {
                if let Some((x, y, cw, ch, px)) = ase::crop(w as u32, h as u32, img) {
                    cels.push(ase::Cel { layer: li, x, y, opacity: 255, w: cw, h: ch, px });
                }
            }
            out_frames.push(ase::AseFrame { duration_ms: *ms, cels });
        }
        tags.push(ase::Tag { name: tag.clone(), from, to: out_frames.len() - 1 });
    }
    ase::Ase {
        w: w as u32,
        h: h as u32,
        layers,
        frames: out_frames,
        tags,
        slices: vec![ase::Slice { name: "origin".into(), x: ox as i32, y: oy as i32, w: 1, h: 1 }],
    }
}

fn humanoid(draw: &dyn Fn(&mut Spr, &Anim), attack: bool, cast: bool, fly: bool, die: Option<&dyn Fn(&mut Spr)>, ghost: bool) -> Frames {
    let new = || Spr::new(48, 40, 24.0, 32.0, false);
    let fin = |mut s: Spr| {
        if !ghost {
            s.outline();
        }
        s
    };
    let base = Anim { seed: 1.0, ..Default::default() };
    let mut out: Frames = Vec::new();
    let mut s = new();
    draw(&mut s, &base);
    out.push(("idle".into(), vec![(fin(s), 300)]));
    out.push((
        "walk".into(),
        (0..8)
            .map(|k| {
                let mut s = new();
                draw(&mut s, &Anim { walk: k as f32 / 8.0 * TAU, moving: true, t: k as f32 * 0.09, ..base });
                (fin(s), 90)
            })
            .collect(),
    ));
    if attack {
        out.push((
            "attack".into(),
            (0..8)
                .map(|k| {
                    let mut s = new();
                    draw(&mut s, &Anim { attack: Some((k as f32 + 0.5) / 8.0), ..base });
                    (fin(s), 45)
                })
                .collect(),
        ));
    }
    if cast {
        out.push((
            "cast".into(),
            (0..8)
                .map(|k| {
                    let mut s = new();
                    draw(&mut s, &Anim { cast: Some((k as f32 + 0.5) / 8.0), t: k as f32 * 0.075, ..base });
                    (fin(s), 75)
                })
                .collect(),
        ));
    }
    if fly {
        out.push((
            "fly".into(),
            (0..6)
                .map(|k| {
                    let mut s = new();
                    s.set_tilt((k as f32 / 6.0 * TAU).sin() * 0.8, (0.0, -7.0));
                    draw(&mut s, &Anim { airborne: true, ..base });
                    (fin(s), 90)
                })
                .collect(),
        ));
    }
    if let Some(dead) = die {
        out.push((
            "fall".into(),
            (0..6)
                .map(|k| {
                    let mut s = new();
                    s.set_tilt(rig::fall_tilt(k as f32 / 5.0 * 0.55), (0.0, 0.0));
                    draw(&mut s, &base);
                    (fin(s), 90)
                })
                .collect(),
        ));
        let mut s = new();
        dead(&mut s);
        out.push(("dead".into(), vec![(fin(s), 300)]));
    }
    out
}

/// Палитры персонажей при экспорте (плащ и свечение — метками).
pub fn export_looks() -> HashMap<&'static str, Look> {
    let mut m = HashMap::new();
    let mut k = Look::default();
    k.metal = rgb(0.50, 0.54, 0.62);
    k.cape = MARK_CAPE;
    k.shield = rgb(0.55, 0.45, 0.18);
    m.insert("knight", k);
    let mut g = Look::default();
    g.robe = rgb(0.34, 0.36, 0.48);
    g.glow = MARK_GLOW;
    m.insert("mage", g);
    let mut n = Look::default();
    n.robe = rgb(0.24, 0.10, 0.30);
    n.glow = MARK_GLOW;
    n.bone = rgb(0.70, 0.68, 0.56);
    m.insert("necro", n);
    let mut s = Look::default();
    s.bone = rgb(0.70, 0.68, 0.56);
    s.eye = MARK_GLOW;
    s.metal = rgb(0.38, 0.32, 0.26);
    m.insert("skeleton", s);
    let mut v = Look::default();
    v.robe = rgb(0.30, 0.22, 0.15);
    v.metal = rgb(0.22, 0.17, 0.12);
    v.glow = MARK_GLOW;
    m.insert("villager", v);
    let mut st = Look::default();
    st.glow = MARK_GLOW;
    m.insert("stag", st);
    m
}

/// Выгрузить все риги в файлы Aseprite. Существующие файлы не трогаем
/// (там могут быть твои правки), если не передан force.
pub fn export(dir: &Path, force: bool) -> Result<Vec<String>, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let looks = export_looks();
    let hum = (48, 40, 24.0, 32.0);
    let kn = looks["knight"];
    let mg = looks["mage"];
    let nc = looks["necro"];
    let sk = looks["skeleton"];
    let vl = looks["villager"];
    let st = looks["stag"];
    let knight_dead = |s: &mut Spr| {
        s.set_tilt(-PI / 2.0, (0.0, 0.0));
        rig::knight(s, &kn, &Anim::default());
    };
    let mage_dead = |s: &mut Spr| {
        s.set_tilt(-PI / 2.0, (0.0, 0.0));
        rig::mage(s, &mg, &Anim::default(), false);
    };
    let necro_dead = |s: &mut Spr| {
        s.set_tilt(-PI / 2.0, (0.0, 0.0));
        rig::mage(s, &nc, &Anim::default(), true);
    };
    let bones = |s: &mut Spr| rig::bones(s, &sk, 1.0);
    let sets: Vec<(&str, Frames, (i32, i32, f32, f32))> = vec![
        ("knight", humanoid(&|s, a| rig::knight(s, &kn, a), true, false, true, Some(&knight_dead), false), hum),
        ("mage", humanoid(&|s, a| rig::mage(s, &mg, a, false), false, true, true, Some(&mage_dead), false), hum),
        ("necro", humanoid(&|s, a| rig::mage(s, &nc, a, true), false, true, true, Some(&necro_dead), false), hum),
        ("skeleton", humanoid(&|s, a| rig::skeleton(s, &sk, a), true, false, true, Some(&bones), false), hum),
        ("villager", humanoid(&|s, a| rig::villager(s, &vl, a), false, false, true, None, false), hum),
        ("stag", humanoid(&|s, a| rig::stag(s, &st, a), false, false, false, None, true), hum),
        ("dragon", dragon_frames(), (72, 56, 36.0, 30.0)),
    ];
    let mut written = Vec::new();
    for (name, frames, dims) in sets {
        let path = dir.join(format!("{name}.aseprite"));
        if path.exists() && !force {
            continue;
        }
        let bytes = ase::write(&to_ase(&frames, dims));
        std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        written.push(path.display().to_string());
    }
    Ok(written)
}

fn dragon_frames() -> Frames {
    let moon = rgb(0.95, 0.28, 0.16);
    let period = TAU / 4.5;
    let mk = |breathing: bool| -> Vec<(Spr, u16)> {
        (0..8)
            .map(|k| {
                let mut s = Spr::new(72, 56, 36.0, 30.0, false);
                rig::dragon(&mut s, &Anim { t: k as f32 / 8.0 * period, ..Default::default() }, moon, breathing);
                s.outline();
                (s, 90)
            })
            .collect()
    };
    vec![("fly".into(), mk(false)), ("breath".into(), mk(true))]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_roundtrip() {
        let dir = std::env::temp_dir().join(format!("asciiscape-test-{}", std::process::id()));
        let files = export(&dir, true).unwrap();
        assert_eq!(files.len(), 7);
        let lib = Library::load(dir.clone());
        let k = lib.get("knight").expect("рыцарь загрузился");
        assert_eq!((k.ox, k.oy), (24, 32));
        for t in ["idle", "walk", "attack", "fly", "fall", "dead"] {
            assert!(k.tag(t).is_some(), "нет тега {t}");
        }
        // у рыцаря есть пиксели плаща (красятся) и тела
        let f = &k.frames[k.tag("walk").unwrap().0];
        assert!(f.role.iter().zip(&f.px).any(|(r, p)| *r == ROLE_TINT && p[3] > 0));
        assert!(f.role.iter().zip(&f.px).any(|(r, p)| *r == ROLE_BODY && p[3] > 0));
        let m = lib.get("mage").unwrap();
        let f = &m.frames[m.tag("cast").unwrap().1];
        assert!(f.role.iter().zip(&f.px).any(|(r, p)| *r == ROLE_GLOW && p[3] > 0), "у мага светится посох");
        assert!(lib.get("dragon").unwrap().tag("breath").is_some());
        // экспорт без force не перезаписывает
        assert!(export(&dir, false).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
