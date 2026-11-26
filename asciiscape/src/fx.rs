//! Пост-эффекты на CPU. Bloom = два прохода box-blur ≈ гаусс, O(N) на кадр
//! независимо от радиуса. Позже переедет в compute-шейдер.

use crate::color::Rgb;

fn blur_h(src: &[Rgb], dst: &mut [Rgb], w: usize, h: usize, r: usize) {
    let norm = 1.0 / (2 * r + 1) as f32;
    for y in 0..h {
        let row = &src[y * w..(y + 1) * w];
        let out = &mut dst[y * w..(y + 1) * w];
        let mut acc = Rgb::BLACK;
        for v in row.iter().take(r.min(w - 1) + 1) {
            acc += *v;
        }
        for x in 0..w {
            out[x] = acc * norm;
            if x + r + 1 < w {
                acc += row[x + r + 1];
            }
            if x >= r {
                acc -= row[x - r];
            }
        }
    }
}

fn blur_v(src: &[Rgb], dst: &mut [Rgb], w: usize, h: usize, r: usize) {
    let norm = 1.0 / (2 * r + 1) as f32;
    for x in 0..w {
        let mut acc = Rgb::BLACK;
        for y in 0..=r.min(h - 1) {
            acc += src[y * w + x];
        }
        for y in 0..h {
            dst[y * w + x] = acc * norm;
            if y + r + 1 < h {
                acc += src[(y + r + 1) * w + x];
            }
            if y >= r {
                acc -= src[(y - r) * w + x];
            }
        }
    }
}

/// `out` = свечение карты излучения `src`.
pub fn bloom(src: &[Rgb], w: usize, h: usize, rx: usize, ry: usize, tmp: &mut [Rgb], out: &mut [Rgb]) {
    if w == 0 || h == 0 {
        return;
    }
    blur_h(src, tmp, w, h, rx);
    blur_v(tmp, out, w, h, ry);
    blur_h(out, tmp, w, h, rx);
    blur_v(tmp, out, w, h, ry);
}
