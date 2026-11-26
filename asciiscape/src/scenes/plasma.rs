//! Плазма — стресс-тест: тяжёлая математика в каждой клетке.
//! Удобно мерить, сколько клеток тянет движок (Ctrl+колесо вниз).

use std::f32::consts::TAU;

use crate::color::rgb;
use crate::glyphs::gi;
use crate::grid::Canvas;
use crate::scene::{Ctx, Scene};

pub struct Plasma {
    ramp: Vec<u32>,
}

impl Plasma {
    pub fn new() -> Plasma {
        Plasma { ramp: " .,-~:;=!*#$@".chars().map(gi).collect() }
    }
}

impl Scene for Plasma {
    fn name(&self) -> &'static str {
        "plasma — стресс-тест"
    }

    fn help(&self) -> &'static [&'static str] {
        &["мышь — волны от курсора"]
    }

    fn frame(&mut self, c: &mut Canvas, cx: &Ctx) {
        let g = &mut c.layers[0];
        let (w, h, t) = (g.w, g.h, cx.t);
        let hh = h as f32 * 0.5;
        let (mx, my) = cx.input.mouse.unwrap_or((-1e5, -1e5));
        let last = self.ramp.len() - 1;
        let (ox, oy) = (2.0 * (t / 3.0).sin(), 2.0 * (t / 2.0).cos());
        for y in 0..h {
            let fy = (y as f32 - hh) / hh * 3.0;
            for x in 0..w {
                let fx = (x as f32 - w as f32 * 0.5) / h as f32 * 3.0;
                let mut v = (fx + t).sin() + ((fy + t) * 0.5).sin() + ((fx + fy + t) * 0.5).sin();
                let (px, py) = (fx + ox, fy + oy);
                v += ((px * px + py * py + 1.0).sqrt() + t).sin();
                let (dx, dy) = ((x as f32 - mx) * 0.5, y as f32 - my);
                let d = (dx * dx + dy * dy).sqrt();
                v += (d * 0.6 - t * 5.0).sin() * (-d * 0.04).exp() * 1.5;
                v *= 0.25;
                let i = y * w + x;
                let br = 0.25 + 0.75 * (0.5 + 0.5 * (v * TAU * 1.5 + t).sin());
                g.ch[i] = self.ramp[((br * last as f32 + 0.5) as usize).min(last)];
                let p = v * 0.7 + t * 0.05;
                let c = rgb(
                    0.5 + 0.5 * (TAU * p).cos(),
                    0.5 + 0.5 * (TAU * (p + 0.33)).cos(),
                    0.5 + 0.5 * (TAU * (p + 0.67)).cos(),
                );
                g.fg[i] = c;
                g.bg[i] = c * 0.08;
            }
        }
    }
}
