//! Холст сцены: несколько слоёв символов разного размера + пиксельный слой.

use crate::color::Rgb;
use crate::glyphs::gi;

/// Клетка в формате GPU (12 байт). Цвета — RGBA8; альфа фона = непрозрачность клетки.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Cell {
    pub glyph: u32,
    pub fg: u32,
    pub bg: u32,
}

/// Слой символов: символ + цвет символа + цвет и непрозрачность фона.
pub struct Grid {
    pub w: usize,
    pub h: usize,
    pub ch: Vec<u32>,
    pub fg: Vec<Rgb>,
    pub bg: Vec<Rgb>,
    /// непрозрачность фона клетки (у верхних слоёв обычно 0 — видно то, что ниже)
    pub ba: Vec<f32>,
}

impl Grid {
    pub fn new() -> Grid {
        Grid { w: 0, h: 0, ch: Vec::new(), fg: Vec::new(), bg: Vec::new(), ba: Vec::new() }
    }

    pub fn resize(&mut self, w: usize, h: usize) {
        if (w, h) != (self.w, self.h) {
            self.w = w;
            self.h = h;
            let n = w * h;
            self.ch = vec![0; n];
            self.fg = vec![Rgb::BLACK; n];
            self.bg = vec![Rgb::BLACK; n];
            self.ba = vec![1.0; n];
        }
    }

    /// Полностью прозрачный слой.
    pub fn clear_transparent(&mut self) {
        self.ch.fill(0);
        self.fg.fill(Rgb::BLACK);
        self.bg.fill(Rgb::BLACK);
        self.ba.fill(0.0);
    }

    #[inline]
    pub fn at(&self, x: i32, y: i32) -> Option<usize> {
        if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
            Some(y as usize * self.w + x as usize)
        } else {
            None
        }
    }

    /// Закрасить фон клетки (делает её непрозрачной).
    #[inline]
    pub fn paint(&mut self, i: usize, bg: Rgb) {
        self.bg[i] = bg;
        self.ba[i] = 1.0;
    }

    pub fn text(&mut self, x: i32, y: i32, s: &str, fg: Rgb, bg: Option<Rgb>) {
        for (k, c) in s.chars().enumerate() {
            if let Some(i) = self.at(x + k as i32, y) {
                self.ch[i] = gi(c);
                self.fg[i] = fg;
                if let Some(b) = bg {
                    self.paint(i, b);
                }
            }
        }
    }

    pub fn pack_into(&self, out: &mut Vec<Cell>) {
        out.clear();
        out.extend((0..self.w * self.h).map(|i| {
            let a = (self.ba[i].clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
            Cell { glyph: self.ch[i], fg: self.fg[i].pack(), bg: (self.bg[i].pack() & 0x00ff_ffff) | (a << 24) }
        }));
    }
}

/// Пиксельный слой для того, что символами не нарисовать: мягкие огоньки,
/// искры, сферы, капли. Хранит цвет в «премультиплицированном» виде:
/// `add` — чистое свечение (складывается с тем, что под ним),
/// `put` — непрозрачный пиксель.
pub struct Pixels {
    pub w: usize,
    pub h: usize,
    /// сторона пикселя в экранных пикселях
    pub size: f32,
    pub rgb: Vec<Rgb>,
    pub a: Vec<f32>,
}

impl Pixels {
    pub fn new() -> Pixels {
        Pixels { w: 0, h: 0, size: 1.0, rgb: Vec::new(), a: Vec::new() }
    }

    pub fn resize(&mut self, w: usize, h: usize, size: f32) {
        self.size = size;
        if (w, h) != (self.w, self.h) {
            self.w = w;
            self.h = h;
            self.rgb = vec![Rgb::BLACK; w * h];
            self.a = vec![0.0; w * h];
        }
    }

    pub fn clear(&mut self) {
        self.rgb.fill(Rgb::BLACK);
        self.a.fill(0.0);
    }

    #[inline]
    pub fn at(&self, x: i32, y: i32) -> Option<usize> {
        if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
            Some(y as usize * self.w + x as usize)
        } else {
            None
        }
    }

    /// Свечение (аддитивно).
    #[inline]
    pub fn add(&mut self, x: i32, y: i32, c: Rgb) {
        if let Some(i) = self.at(x, y) {
            self.rgb[i] += c;
        }
    }

    /// Непрозрачный пиксель.
    #[allow(dead_code)]
    #[inline]
    pub fn put(&mut self, x: i32, y: i32, c: Rgb) {
        if let Some(i) = self.at(x, y) {
            self.rgb[i] = c;
            self.a[i] = 1.0;
        }
    }

    /// Наложить цвет с непрозрачностью a.
    #[inline]
    pub fn over(&mut self, x: i32, y: i32, c: Rgb, a: f32) {
        if let Some(i) = self.at(x, y) {
            self.rgb[i] = c * a + self.rgb[i] * (1.0 - a);
            self.a[i] = a + self.a[i] * (1.0 - a);
        }
    }

    /// Мягкий светящийся шар радиуса r (в пикселях).
    pub fn glow(&mut self, cx: f32, cy: f32, r: f32, c: Rgb) {
        let ri = r.ceil() as i32 + 1;
        let (ix, iy) = (cx.floor() as i32, cy.floor() as i32);
        for y in (iy - ri)..=(iy + ri) {
            for x in (ix - ri)..=(ix + ri) {
                let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt() / r.max(0.01);
                if d < 1.0 {
                    let k = (1.0 - d) * (1.0 - d);
                    self.add(x, y, c * k);
                }
            }
        }
    }

    /// Светящаяся линия (для капель, шлейфов, метеоров).
    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, c0: Rgb, c1: Rgb) {
        let n = ((x1 - x0).abs().max((y1 - y0).abs()).ceil() as i32).max(1);
        for k in 0..=n {
            let t = k as f32 / n as f32;
            self.add((x0 + (x1 - x0) * t).floor() as i32, (y0 + (y1 - y0) * t).floor() as i32, c0.lerp(c1, t));
        }
    }

    pub fn pack_into(&self, out: &mut Vec<u32>) {
        out.clear();
        out.extend((0..self.w * self.h).map(|i| {
            let c = self.rgb[i];
            let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
            q(c.r) | (q(c.g) << 8) | (q(c.b) << 16) | (q(self.a[i]) << 24)
        }));
    }
}

/// Всё, во что рисует сцена за кадр.
pub struct Canvas {
    /// слои символов снизу вверх; слой 0 — основной (непрозрачный)
    pub layers: Vec<Grid>,
    /// размер клетки каждого слоя в экранных пикселях
    pub cells: Vec<(f32, f32)>,
    pub pix: Pixels,
}

#[allow(dead_code)]
impl Canvas {
    pub fn new() -> Canvas {
        Canvas { layers: Vec::new(), cells: Vec::new(), pix: Pixels::new() }
    }

    /// Координаты клетки слоя `from` → координаты в клетках слоя `to`.
    #[inline]
    pub fn map(&self, from: usize, to: usize, x: f32, y: f32) -> (f32, f32) {
        let (fw, fh) = self.cells[from];
        let (tw, th) = self.cells[to];
        (x * fw / tw, y * fh / th)
    }

    /// Координаты клетки слоя `from` → координаты в пикселях пиксельного слоя.
    #[inline]
    pub fn to_pix(&self, from: usize, x: f32, y: f32) -> (f32, f32) {
        let (fw, fh) = self.cells[from];
        (x * fw / self.pix.size, y * fh / self.pix.size)
    }
}
