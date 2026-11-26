//! Галерея пиксельных персонажей: все виды и анимации крупно.
//! Удобно смотреть и настраивать риги (`asciiscape gallery`).

use super::rig::{self, Anim, Look, Spr};
use super::sprites::{self, Library};
use crate::color::{rgb, Rgb};
use crate::grid::Canvas;
use crate::scene::{Ctx, Layout, Scene};

pub struct Gallery {
    lib: Library,
}

impl Gallery {
    pub fn new() -> Gallery {
        Gallery { lib: Library::load(sprites::default_dir()) }
    }
}

fn looks() -> [Look; 5] {
    let mut knight = Look::default();
    knight.metal = rgb(0.50, 0.54, 0.62);
    knight.cape = rgb(0.45, 0.06, 0.08);
    knight.shield = rgb(0.55, 0.45, 0.18);
    let mut mage = Look::default();
    mage.robe = rgb(0.34, 0.36, 0.48);
    mage.glow = rgb(0.55, 0.8, 1.0);
    let mut necro = Look::default();
    necro.robe = rgb(0.24, 0.10, 0.30);
    necro.glow = rgb(0.4, 1.0, 0.35);
    necro.bone = rgb(0.70, 0.68, 0.56);
    let mut skel = Look::default();
    skel.bone = rgb(0.70, 0.68, 0.56);
    skel.eye = rgb(0.35, 1.0, 0.45);
    skel.metal = rgb(0.38, 0.32, 0.26);
    let mut vil = Look::default();
    vil.robe = rgb(0.30, 0.22, 0.15);
    vil.glow = rgb(0.6, 0.9, 1.0);
    [knight, mage, necro, skel, vil]
}

impl Scene for Gallery {
    fn name(&self) -> &'static str {
        "gallery — пиксельные персонажи"
    }

    fn layout(&self) -> Layout {
        Layout { scales: vec![1.0], pixel: Some((0, 0.5)) }
    }

    fn help(&self) -> &'static [&'static str] {
        &["показывает assets/sprites/*.aseprite; сохранишь в Aseprite — обновится само",
          "нет файлов — показывает риги из кода (asciiscape export-sprites)"]
    }

    fn frame(&mut self, c: &mut Canvas, cx: &Ctx) {
        self.lib.poll();
        if !self.lib.names().is_empty() {
            self.files(c, cx.t);
            return;
        }
        let t = cx.t;
        let (cw, ch) = c.cells[0];
        let ps = c.pix.size;
        let g = &mut c.layers[0];
        for y in 0..g.h {
            let col = rgb(0.03, 0.025, 0.06).lerp(rgb(0.10, 0.05, 0.11), y as f32 / g.h as f32);
            for x in 0..g.w {
                let i = y * g.w + x;
                g.ch[i] = 0;
                g.paint(i, col);
            }
        }
        let [knight, mage, necro, skel, vil] = looks();
        let walk = |moving: bool| Anim { walk: t * 7.0, moving, t, seed: 1.0, ..Default::default() };
        let cyc = |speed: f32| (t * speed).fract();
        type Draw<'a> = Box<dyn Fn(&mut Spr) + 'a>;
        let items: Vec<(&str, Draw, bool)> = vec![
            ("рыцарь: шаг", Box::new(|s: &mut Spr| rig::knight(s, &knight, &walk(true))), false),
            ("удар", Box::new(|s: &mut Spr| rig::knight(s, &knight, &Anim { attack: Some(cyc(1.4)), ..walk(false) })), false),
            ("от молнии", Box::new(|s: &mut Spr| {
                s.set_tilt((t * 3.0).sin() * 0.8, (0.0, -7.0));
                rig::knight(s, &knight, &Anim { airborne: true, ..walk(false) })
            }), false),
            ("падение", Box::new(|s: &mut Spr| {
                s.set_tilt(rig::fall_tilt((t % 2.5) * 0.8), (0.0, 0.0));
                rig::knight(s, &knight, &walk(false))
            }), false),
            ("маг: шаг", Box::new(|s: &mut Spr| rig::mage(s, &mage, &walk(true), false)), false),
            ("заклинание", Box::new(|s: &mut Spr| rig::mage(s, &mage, &Anim { cast: Some(cyc(0.8)), ..walk(false) }, false)), false),
            ("некромант", Box::new(|s: &mut Spr| rig::mage(s, &necro, &walk(true), true)), false),
            ("его чары", Box::new(|s: &mut Spr| rig::mage(s, &necro, &Anim { cast: Some(cyc(0.8)), ..walk(false) }, true)), false),
            ("скелет: шаг", Box::new(|s: &mut Spr| rig::skeleton(s, &skel, &walk(true))), false),
            ("удар", Box::new(|s: &mut Spr| rig::skeleton(s, &skel, &Anim { attack: Some(cyc(1.2)), ..walk(false) })), false),
            ("рассыпался", Box::new(|s: &mut Spr| rig::bones(s, &skel, 1.0)), false),
            ("путник с фонарём", Box::new(|s: &mut Spr| rig::villager(s, &vil, &walk(true))), false),
            ("призрачный олень", Box::new(|s: &mut Spr| rig::stag(s, &vil, &walk(true))), true),
        ];
        let cols = 4;
        let pw = c.pix.w as i32;
        let slot = (pw / cols).max(30);
        for (k, (label, draw, ghost)) in items.iter().enumerate() {
            let (col, row) = (k as i32 % cols, k as i32 / cols);
            let fx = slot / 2 + col * slot;
            let fy = 26 + row * 30;
            let mut s = Spr::new(48, 40, 24.0, 32.0, false);
            draw(&mut s);
            if !ghost {
                s.outline();
            }
            s.blit(&mut c.pix, fx, fy, 1.0, Rgb::BLACK, 1.0, *ghost);
            let gx = ((fx as f32 * ps) / cw) as i32 - label.chars().count() as i32 / 2;
            let gy = (((fy + 6) as f32 * ps) / ch) as i32;
            c.layers[0].text(gx, gy, label, rgb(0.6, 0.6, 0.7), None);
        }
        // дракон
        let mut s = Spr::new(72, 56, 36.0, 30.0, false);
        rig::dragon(&mut s, &Anim { t, ..Default::default() }, rgb(0.95, 0.28, 0.16), (t % 3.0) < 1.0);
        s.outline();
        let (fx, fy) = (slot / 2 + slot, 26 + 3 * 30 + 6);
        s.blit(&mut c.pix, fx + slot, fy, 1.6, Rgb::BLACK, 1.0, false);
        let gx = (((fx + slot) as f32 * ps) / cw) as i32 - 3;
        c.layers[0].text(gx, (((fy + 12) as f32 * ps) / ch) as i32, "дракон", rgb(0.6, 0.6, 0.7), None);
    }
}

impl Gallery {
    /// Все файлы Aseprite: строка — персонаж, колонка — тег анимации.
    fn files(&mut self, c: &mut Canvas, t: f32) {
        let (cw, ch) = c.cells[0];
        let ps = c.pix.size;
        let g = &mut c.layers[0];
        for i in 0..g.w * g.h {
            g.ch[i] = 0;
            g.paint(i, rgb(0.05, 0.04, 0.08));
        }
        let looks = looks();
        let names = self.lib.names();
        let row_h = |n: &str| if n == "dragon" { 46 } else { 27 };
        let total: i32 = names.iter().map(|n| row_h(n)).sum();
        let mut top = ((c.pix.h as i32 - total) / 2).max(2);
        let pw = c.pix.w as i32;
        for name in names.iter() {
            let Some(sh) = self.lib.get(name) else { continue };
            let tags = self.lib.tags(name);
            let col_w = (pw - 40) / tags.len().max(1) as i32;
            let rh = row_h(name);
            let fy = top + rh - 7;
            let gy = ((fy + 2) as f32 * ps / ch).ceil() as i32;
            top += rh;
            c.layers[0].text(1, ((fy - 6) as f32 * ps / ch) as i32, name, rgb(0.85, 0.75, 0.5), None);
            let (cape, glow) = match name.as_str() {
                "knight" => (looks[0].cape, Rgb::BLACK),
                "mage" => (Rgb::BLACK, looks[1].glow),
                "necro" => (Rgb::BLACK, looks[2].glow),
                "skeleton" => (Rgb::BLACK, looks[3].eye),
                "villager" => (Rgb::BLACK, rgb(1.0, 0.75, 0.35)),
                "dragon" => (Rgb::BLACK, rgb(1.0, 0.35, 0.1)),
                _ => (rgb(0.45, 0.06, 0.08), looks[4].glow),
            };
            let fy = if name == "dragon" { fy - 12 } else { fy };
            for (k, tag) in tags.iter().enumerate() {
                let fx = 40 + col_w * k as i32 + col_w / 2;
                let looped = !matches!(tag.as_str(), "fall");
                let fi = sh.at_time(tag, if looped { t } else { t % (sh.len_secs(tag).unwrap_or(1.0) + 1.0) }, looped).unwrap_or(0);
                let ghost = name == "stag";
                sh.draw(fi, &mut c.pix, fx, fy, false, 1.0, Rgb::BLACK, if ghost { 0.6 } else { 1.0 }, cape, glow, ghost);
                let gx = (fx as f32 * ps / cw) as i32 - tag.chars().count() as i32 / 2;
                c.layers[0].text(gx, gy, tag, rgb(0.55, 0.55, 0.65), None);
            }
        }
    }
}
