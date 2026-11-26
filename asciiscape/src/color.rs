//! Цвет RGB во float: сцены складывают свет, смешивают туман и т.п.,
//! а в u8 он пакуется только перед отправкой на GPU.

use std::ops::{Add, AddAssign, Mul, MulAssign, Sub, SubAssign};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rgb {
    pub r: f32,
    pub g: f32,
    pub b: f32,
}

pub const fn rgb(r: f32, g: f32, b: f32) -> Rgb {
    Rgb { r, g, b }
}

impl Rgb {
    pub const BLACK: Rgb = rgb(0.0, 0.0, 0.0);

    #[inline]
    pub const fn splat(v: f32) -> Rgb {
        rgb(v, v, v)
    }

    #[inline]
    pub fn lerp(self, o: Rgb, k: f32) -> Rgb {
        self + (o - self) * k
    }

    #[inline]
    pub fn max_c(self) -> f32 {
        self.r.max(self.g).max(self.b)
    }

    /// RGBA8, R в младшем байте — так его распакует `unpack4x8unorm` в шейдере.
    #[inline]
    pub fn pack(self) -> u32 {
        #[inline]
        fn c(v: f32) -> u32 {
            (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u32
        }
        c(self.r) | (c(self.g) << 8) | (c(self.b) << 16) | 0xff00_0000
    }
}

impl Add for Rgb {
    type Output = Rgb;
    #[inline]
    fn add(self, o: Rgb) -> Rgb {
        rgb(self.r + o.r, self.g + o.g, self.b + o.b)
    }
}

impl Sub for Rgb {
    type Output = Rgb;
    #[inline]
    fn sub(self, o: Rgb) -> Rgb {
        rgb(self.r - o.r, self.g - o.g, self.b - o.b)
    }
}

impl Mul<f32> for Rgb {
    type Output = Rgb;
    #[inline]
    fn mul(self, k: f32) -> Rgb {
        rgb(self.r * k, self.g * k, self.b * k)
    }
}

impl Mul<Rgb> for Rgb {
    type Output = Rgb;
    #[inline]
    fn mul(self, o: Rgb) -> Rgb {
        rgb(self.r * o.r, self.g * o.g, self.b * o.b)
    }
}

impl AddAssign for Rgb {
    #[inline]
    fn add_assign(&mut self, o: Rgb) {
        self.r += o.r;
        self.g += o.g;
        self.b += o.b;
    }
}

impl SubAssign for Rgb {
    #[inline]
    fn sub_assign(&mut self, o: Rgb) {
        self.r -= o.r;
        self.g -= o.g;
        self.b -= o.b;
    }
}

impl MulAssign<f32> for Rgb {
    #[inline]
    fn mul_assign(&mut self, k: f32) {
        self.r *= k;
        self.g *= k;
        self.b *= k;
    }
}

pub fn hsv(h: f32, s: f32, v: f32) -> Rgb {
    let h = h.rem_euclid(1.0) * 6.0;
    let i = h.floor() as i32;
    let f = h - i as f32;
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    match i % 6 {
        0 => rgb(v, t, p),
        1 => rgb(q, v, p),
        2 => rgb(p, v, t),
        3 => rgb(p, q, v),
        4 => rgb(t, p, v),
        _ => rgb(v, p, q),
    }
}
