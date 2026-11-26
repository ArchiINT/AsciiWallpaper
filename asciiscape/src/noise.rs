//! Детерминированный шум и хэши. Мир строится из (seed, координаты),
//! поэтому любой его кусок можно сгенерировать заново в любой момент —
//! хранить весь мир не нужно.

#[inline]
pub fn hash32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x
}

#[inline]
pub fn hash3(a: i32, b: i32, seed: u32) -> u32 {
    hash32((a as u32).wrapping_mul(0x9E37_79B1) ^ hash32((b as u32).wrapping_mul(0x85EB_CA77) ^ hash32(seed)))
}

/// Хэш → [0, 1).
#[inline]
pub fn unit(h: u32) -> f32 {
    (h >> 8) as f32 * (1.0 / 16_777_216.0)
}

pub fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Value noise в [0, 1].
pub fn vnoise(x: f32, y: f32, seed: u32) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (x - ix, y - iy);
    let (ux, uy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let (i, j) = (ix as i32, iy as i32);
    let a = unit(hash3(i, j, seed));
    let b = unit(hash3(i + 1, j, seed));
    let c = unit(hash3(i, j + 1, seed));
    let d = unit(hash3(i + 1, j + 1, seed));
    a + (b - a) * ux + (c - a) * uy + (a - b - c + d) * ux * uy
}

/// Фрактальный шум (сумма октав), нормирован в [0, 1].
pub fn fbm(mut x: f32, mut y: f32, octaves: u32, seed: u32) -> f32 {
    let (mut f, mut amp, mut norm) = (0.0f32, 0.5f32, 0.0f32);
    for o in 0..octaves {
        f += amp * vnoise(x, y, seed.wrapping_add(o));
        norm += amp;
        let nx = 1.7 * x + 1.1 * y + 3.1;
        y = -1.1 * x + 1.7 * y + 1.7;
        x = nx;
        amp *= 0.5;
    }
    f / norm
}

/// SplitMix64 — маленький быстрый ГПСЧ для генерации чанков.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed ^ 0x9E37_79B9_7F4A_7C15)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// [0, 1)
    pub fn f32(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 * (1.0 / 16_777_216.0)
    }

    pub fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.f32()
    }

    /// [a, b)
    pub fn irange(&mut self, a: i32, b: i32) -> i32 {
        if b <= a {
            return a;
        }
        a + (self.next_u64() % (b - a) as u64) as i32
    }

    pub fn chance(&mut self, p: f32) -> bool {
        self.f32() < p
    }

    /// Нормальное распределение (Бокс — Мюллер).
    pub fn normal(&mut self) -> f32 {
        let u1 = self.f32().max(1e-7);
        let u2 = self.f32();
        (-2.0 * u1.ln()).sqrt() * (std::f32::consts::TAU * u2).cos()
    }
}
