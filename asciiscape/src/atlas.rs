//! Атлас шрифта: все глифы один раз растеризуются в текстуру-сетку.
//! Блочные символы (█▀▄░ и линии) рисуются процедурно, чтобы стыковались
//! без щелей при любом размере клетки.

use fontdue::{Font, FontSettings};

use crate::glyphs;

pub struct Atlas {
    pub cell_w: u32,
    pub cell_h: u32,
    pub cols: u32,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

pub fn load_font(path: Option<&str>) -> Result<Font, String> {
    let mut candidates: Vec<String> = path.into_iter().map(String::from).collect();
    candidates.extend(
        [
            "/usr/share/fonts/TTF/JetBrainsMono-Regular.ttf",
            "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
            "/usr/share/fonts/noto/NotoSansMono-Regular.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        ]
        .map(String::from),
    );
    // последний шанс — спросить fontconfig
    if let Ok(out) = std::process::Command::new("fc-match").args(["-f", "%{file}", "monospace"]).output() {
        if let Ok(p) = String::from_utf8(out.stdout) {
            candidates.push(p);
        }
    }
    for p in &candidates {
        if let Ok(bytes) = std::fs::read(p) {
            return Font::from_bytes(bytes, FontSettings::default()).map_err(|e| format!("{p}: {e}"));
        }
    }
    Err(format!("не нашёл моноширинный шрифт, пробовал: {candidates:?}"))
}

fn procedural(c: char, x: u32, y: u32, w: u32, h: u32) -> Option<u8> {
    let on = |b: bool| -> u8 {
        if b {
            255
        } else {
            0
        }
    };
    let t = (w / 8).max(1); // толщина линий
    Some(match c {
        '█' => 255,
        '▀' => on(y < h / 2),
        '▄' => on(y >= h / 2),
        '▌' => on(x < w / 2),
        '▐' => on(x >= w / 2),
        '░' => 70,
        '▒' => 130,
        '▓' => 190,
        '▁' => on(y >= h - (h / 8).max(1)),
        '─' => on(y >= h / 2 - t / 2 && y < h / 2 - t / 2 + t),
        '│' => on(x >= w / 2 - t / 2 && x < w / 2 - t / 2 + t),
        c if ('\u{2800}'..='\u{28FF}').contains(&c) => {
            // точки Брайля: 2 колонки × 4 строки, круглые, со сглаживанием
            let bits = c as u32 - 0x2800;
            let pos = [(0, 0), (0, 1), (0, 2), (1, 0), (1, 1), (1, 2), (0, 3), (1, 3)];
            let r = (w as f32 * 0.19).min(h as f32 * 0.10).max(0.7);
            let mut v = 0.0f32;
            for (b, &(cx, cy)) in pos.iter().enumerate() {
                if (bits >> b) & 1 == 1 {
                    let px = (cx as f32 + 0.5) * w as f32 / 2.0;
                    let py = (cy as f32 + 0.5) * h as f32 / 4.0;
                    let d = ((x as f32 + 0.5 - px).powi(2) + (y as f32 + 0.5 - py).powi(2)).sqrt();
                    v = v.max((r + 0.5 - d).clamp(0.0, 1.0));
                }
            }
            (v * 255.0) as u8
        }
        _ => return None,
    })
}

impl Atlas {
    pub fn new(font: &Font, px: f32) -> Atlas {
        let lm = font.horizontal_line_metrics(px).expect("в шрифте нет горизонтальных метрик");
        let cell_w = font.metrics('M', px).advance_width.round().max(1.0) as u32;
        let cell_h = (lm.ascent - lm.descent).ceil().max(1.0) as u32;
        let baseline = lm.ascent.round() as i32;

        let chars = glyphs::all_chars();
        let cols = 16u32;
        let rows = (chars.len() as u32).div_ceil(cols);
        let (width, height) = (cols * cell_w, rows * cell_h);
        let mut pixels = vec![0u8; (width * height) as usize];

        let missing: String = chars
            .iter()
            .filter(|&&c| c != ' ' && procedural(c, 0, 0, 1, 1).is_none() && font.lookup_glyph_index(c) == 0)
            .collect();
        if !missing.is_empty() {
            eprintln!("asciiscape: в шрифте нет символов: {missing}");
        }
        for (i, &c) in chars.iter().enumerate() {
            let tx = (i as u32 % cols) * cell_w;
            let ty = (i as u32 / cols) * cell_h;
            if procedural(c, 0, 0, cell_w, cell_h).is_some() {
                for y in 0..cell_h {
                    for x in 0..cell_w {
                        pixels[((ty + y) * width + tx + x) as usize] = procedural(c, x, y, cell_w, cell_h).unwrap();
                    }
                }
                continue;
            }
            let (m, bmp) = font.rasterize(c, px);
            let ox = m.xmin;
            let oy = baseline - (m.height as i32 + m.ymin);
            for gy in 0..m.height {
                for gx in 0..m.width {
                    let (x, y) = (ox + gx as i32, oy + gy as i32);
                    if x < 0 || y < 0 || x >= cell_w as i32 || y >= cell_h as i32 {
                        continue;
                    }
                    let p = &mut pixels[((ty + y as u32) * width + tx + x as u32) as usize];
                    *p = (*p).max(bmp[gy * m.width + gx]);
                }
            }
        }
        Atlas { cell_w, cell_h, cols, width, height, pixels }
    }
}
