//! Минимальное чтение/запись файлов Aseprite (.aseprite / .ase).
//! Спецификация: https://github.com/aseprite/aseprite/blob/main/docs/ase-file-specs.md
//!
//! Поддерживается то, что нужно ассетам: RGBA / оттенки серого / палитра,
//! обычные слои (в т.ч. скрытые и в группах), сжатые / сырые / связанные
//! кадры-«cel», теги анимаций, длительности кадров и срезы (slice).

use std::io::{Read, Write};

use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;

pub type Rgba = [u8; 4];

pub struct Cel {
    pub layer: usize,
    pub x: i32,
    pub y: i32,
    pub opacity: u8,
    pub w: u32,
    pub h: u32,
    pub px: Vec<Rgba>,
}

pub struct AseFrame {
    pub duration_ms: u16,
    pub cels: Vec<Cel>,
}

pub struct Layer {
    pub name: String,
    pub visible: bool,
    /// 0 — обычный, 1 — группа, 2 — тайлмап
    pub kind: u16,
}

pub struct Tag {
    pub name: String,
    pub from: usize,
    pub to: usize,
}

pub struct Slice {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

pub struct Ase {
    pub w: u32,
    pub h: u32,
    pub layers: Vec<Layer>,
    pub frames: Vec<AseFrame>,
    pub tags: Vec<Tag>,
    pub slices: Vec<Slice>,
}

// ─────────────────────────────────── чтение ───────────────────────────────

struct Rd<'a> {
    b: &'a [u8],
    p: usize,
}

impl<'a> Rd<'a> {
    fn need(&self, n: usize) -> Result<(), String> {
        if self.p + n > self.b.len() {
            Err("файл обрезан".into())
        } else {
            Ok(())
        }
    }
    fn u8(&mut self) -> Result<u8, String> {
        self.need(1)?;
        self.p += 1;
        Ok(self.b[self.p - 1])
    }
    fn u16(&mut self) -> Result<u16, String> {
        self.need(2)?;
        self.p += 2;
        Ok(u16::from_le_bytes([self.b[self.p - 2], self.b[self.p - 1]]))
    }
    fn i16(&mut self) -> Result<i16, String> {
        Ok(self.u16()? as i16)
    }
    fn u32(&mut self) -> Result<u32, String> {
        self.need(4)?;
        self.p += 4;
        Ok(u32::from_le_bytes(self.b[self.p - 4..self.p].try_into().unwrap()))
    }
    fn i32(&mut self) -> Result<i32, String> {
        Ok(self.u32()? as i32)
    }
    fn skip(&mut self, n: usize) -> Result<(), String> {
        self.need(n)?;
        self.p += n;
        Ok(())
    }
    fn bytes(&mut self, n: usize) -> Result<&'a [u8], String> {
        self.need(n)?;
        self.p += n;
        Ok(&self.b[self.p - n..self.p])
    }
    fn string(&mut self) -> Result<String, String> {
        let n = self.u16()? as usize;
        Ok(String::from_utf8_lossy(self.bytes(n)?).into_owned())
    }
}

pub fn read(data: &[u8]) -> Result<Ase, String> {
    let mut r = Rd { b: data, p: 0 };
    r.u32()?;
    if r.u16()? != 0xA5E0 {
        return Err("это не файл Aseprite".into());
    }
    let nframes = r.u16()? as usize;
    let w = r.u16()? as u32;
    let h = r.u16()? as u32;
    let depth = r.u16()?;
    r.skip(4 + 2 + 8)?;
    let transparent = r.u8()?;
    r.skip(3 + 2 + 1 + 1 + 2 + 2 + 2 + 2 + 84)?;
    if r.p != 128 {
        return Err("неверный заголовок".into());
    }
    let mut palette: Vec<Rgba> = vec![[0, 0, 0, 0]; 256];
    let mut layers = Vec::new();
    let mut frames = Vec::new();
    let mut tags = Vec::new();
    let mut slices = Vec::new();

    for fi in 0..nframes {
        let start = r.p;
        let fbytes = r.u32()? as usize;
        if r.u16()? != 0xF1FA {
            return Err(format!("кадр {fi}: неверная сигнатура"));
        }
        let old_n = r.u16()? as usize;
        let duration_ms = r.u16()?;
        r.skip(2)?;
        let new_n = r.u32()? as usize;
        let nchunks = if new_n == 0 { old_n } else { new_n };
        let mut cels: Vec<Cel> = Vec::new();
        for _ in 0..nchunks {
            let cstart = r.p;
            let csize = r.u32()? as usize;
            let ctype = r.u16()?;
            let mut c = Rd { b: &data[..(cstart + csize).min(data.len())], p: r.p };
            match ctype {
                0x2004 => {
                    let flags = c.u16()?;
                    let kind = c.u16()?;
                    c.skip(2 + 2 + 2 + 2 + 1 + 3)?;
                    let name = c.string()?;
                    layers.push(Layer { name, visible: flags & 1 != 0, kind });
                }
                0x2005 => {
                    let layer = c.u16()? as usize;
                    let x = c.i16()? as i32;
                    let y = c.i16()? as i32;
                    let opacity = c.u8()?;
                    let ctype = c.u16()?;
                    c.skip(2 + 5)?;
                    match ctype {
                        0 | 2 => {
                            let cw = c.u16()? as u32;
                            let ch = c.u16()? as u32;
                            let raw: Vec<u8> = if ctype == 0 {
                                c.bytes(c.b.len() - c.p)?.to_vec()
                            } else {
                                let mut out = Vec::new();
                                ZlibDecoder::new(&c.b[c.p..]).read_to_end(&mut out).map_err(|e| format!("zlib: {e}"))?;
                                out
                            };
                            let n = (cw * ch) as usize;
                            let px: Vec<Rgba> = match depth {
                                32 => raw.chunks_exact(4).take(n).map(|p| [p[0], p[1], p[2], p[3]]).collect(),
                                16 => raw.chunks_exact(2).take(n).map(|p| [p[0], p[0], p[0], p[1]]).collect(),
                                8 => raw
                                    .iter()
                                    .take(n)
                                    .map(|&i| if i == transparent { [0, 0, 0, 0] } else { palette[i as usize] })
                                    .collect(),
                                d => return Err(format!("глубина цвета {d} не поддерживается")),
                            };
                            if px.len() == n {
                                cels.push(Cel { layer, x, y, opacity, w: cw, h: ch, px });
                            }
                        }
                        1 => {
                            // связанный cel: копия из другого кадра
                            let link = c.u16()? as usize;
                            if let Some(f) = frames.get(link) {
                                let f: &AseFrame = f;
                                if let Some(src) = f.cels.iter().find(|s| s.layer == layer) {
                                    cels.push(Cel { layer, x, y, opacity, w: src.w, h: src.h, px: src.px.clone() });
                                }
                            }
                        }
                        _ => {}
                    }
                }
                0x2018 => {
                    let n = c.u16()? as usize;
                    c.skip(8)?;
                    for _ in 0..n {
                        let from = c.u16()? as usize;
                        let to = c.u16()? as usize;
                        c.skip(1 + 2 + 6 + 3 + 1)?;
                        let name = c.string()?;
                        tags.push(Tag { name, from, to });
                    }
                }
                0x2019 => {
                    let _size = c.u32()?;
                    let first = c.u32()? as usize;
                    let last = c.u32()? as usize;
                    c.skip(8)?;
                    for i in first..=last {
                        let flags = c.u16()?;
                        let col = [c.u8()?, c.u8()?, c.u8()?, c.u8()?];
                        if flags & 1 != 0 {
                            c.string()?;
                        }
                        if i < 256 {
                            palette[i] = col;
                        }
                    }
                }
                0x2022 => {
                    let nkeys = c.u32()?;
                    let flags = c.u32()?;
                    c.skip(4)?;
                    let name = c.string()?;
                    for k in 0..nkeys {
                        c.u32()?;
                        let x = c.i32()?;
                        let y = c.i32()?;
                        let sw = c.u32()?;
                        let sh = c.u32()?;
                        if flags & 1 != 0 {
                            c.skip(16)?;
                        }
                        if flags & 2 != 0 {
                            c.skip(8)?;
                        }
                        if k == 0 {
                            slices.push(Slice { name: name.clone(), x, y, w: sw, h: sh });
                        }
                    }
                }
                _ => {}
            }
            r.p = cstart + csize;
        }
        frames.push(AseFrame { duration_ms, cels });
        r.p = start + fbytes;
    }
    Ok(Ase { w, h, layers, frames, tags, slices })
}

// ─────────────────────────────────── запись ───────────────────────────────

fn chunk(out: &mut Vec<u8>, ty: u16, body: &[u8]) {
    out.extend_from_slice(&((body.len() + 6) as u32).to_le_bytes());
    out.extend_from_slice(&ty.to_le_bytes());
    out.extend_from_slice(body);
}

fn put_str(b: &mut Vec<u8>, s: &str) {
    b.extend_from_slice(&(s.len() as u16).to_le_bytes());
    b.extend_from_slice(s.as_bytes());
}

/// Записать RGBA-файл. Палитра собирается из использованных цветов —
/// в Aseprite она сразу видна и удобна для правок.
pub fn write(a: &Ase) -> Vec<u8> {
    let mut colors: Vec<Rgba> = Vec::new();
    'outer: for f in &a.frames {
        for c in &f.cels {
            for p in &c.px {
                if p[3] > 0 && !colors.contains(p) {
                    colors.push(*p);
                    if colors.len() >= 256 {
                        break 'outer;
                    }
                }
            }
        }
    }
    if colors.is_empty() {
        colors.push([0, 0, 0, 255]);
    }

    let mut body = Vec::new();
    for (fi, f) in a.frames.iter().enumerate() {
        let mut chunks = Vec::new();
        let mut n = 0u32;
        if fi == 0 {
            // палитра
            let mut b = Vec::new();
            b.extend_from_slice(&(colors.len() as u32).to_le_bytes());
            b.extend_from_slice(&0u32.to_le_bytes());
            b.extend_from_slice(&((colors.len() - 1) as u32).to_le_bytes());
            b.extend_from_slice(&[0; 8]);
            for c in &colors {
                b.extend_from_slice(&0u16.to_le_bytes());
                b.extend_from_slice(c);
            }
            chunk(&mut chunks, 0x2019, &b);
            n += 1;
            for l in &a.layers {
                let mut b = Vec::new();
                b.extend_from_slice(&(if l.visible { 3u16 } else { 2u16 }).to_le_bytes());
                b.extend_from_slice(&l.kind.to_le_bytes());
                b.extend_from_slice(&[0; 2 + 2 + 2 + 2]);
                b.push(255);
                b.extend_from_slice(&[0; 3]);
                put_str(&mut b, &l.name);
                chunk(&mut chunks, 0x2004, &b);
                n += 1;
            }
            if !a.tags.is_empty() {
                let mut b = Vec::new();
                b.extend_from_slice(&(a.tags.len() as u16).to_le_bytes());
                b.extend_from_slice(&[0; 8]);
                let tag_colors = [[0xd0, 0x50, 0x50], [0x50, 0xa0, 0xd0], [0x60, 0xc0, 0x60], [0xd0, 0xb0, 0x40], [0xa0, 0x60, 0xd0]];
                for (k, t) in a.tags.iter().enumerate() {
                    b.extend_from_slice(&(t.from as u16).to_le_bytes());
                    b.extend_from_slice(&(t.to as u16).to_le_bytes());
                    b.push(0);
                    b.extend_from_slice(&0u16.to_le_bytes());
                    b.extend_from_slice(&[0; 6]);
                    b.extend_from_slice(&tag_colors[k % tag_colors.len()]);
                    b.push(0);
                    put_str(&mut b, &t.name);
                }
                chunk(&mut chunks, 0x2018, &b);
                n += 1;
            }
            for s in &a.slices {
                let mut b = Vec::new();
                b.extend_from_slice(&1u32.to_le_bytes());
                b.extend_from_slice(&0u32.to_le_bytes());
                b.extend_from_slice(&0u32.to_le_bytes());
                put_str(&mut b, &s.name);
                b.extend_from_slice(&0u32.to_le_bytes());
                b.extend_from_slice(&s.x.to_le_bytes());
                b.extend_from_slice(&s.y.to_le_bytes());
                b.extend_from_slice(&s.w.to_le_bytes());
                b.extend_from_slice(&s.h.to_le_bytes());
                chunk(&mut chunks, 0x2022, &b);
                n += 1;
            }
        }
        for c in &f.cels {
            let mut b = Vec::new();
            b.extend_from_slice(&(c.layer as u16).to_le_bytes());
            b.extend_from_slice(&(c.x as i16).to_le_bytes());
            b.extend_from_slice(&(c.y as i16).to_le_bytes());
            b.push(c.opacity);
            b.extend_from_slice(&2u16.to_le_bytes());
            b.extend_from_slice(&0i16.to_le_bytes());
            b.extend_from_slice(&[0; 5]);
            b.extend_from_slice(&(c.w as u16).to_le_bytes());
            b.extend_from_slice(&(c.h as u16).to_le_bytes());
            let mut z = ZlibEncoder::new(Vec::new(), Compression::default());
            for p in &c.px {
                z.write_all(p).unwrap();
            }
            b.extend_from_slice(&z.finish().unwrap());
            chunk(&mut chunks, 0x2005, &b);
            n += 1;
        }
        body.extend_from_slice(&((chunks.len() + 16) as u32).to_le_bytes());
        body.extend_from_slice(&0xF1FAu16.to_le_bytes());
        body.extend_from_slice(&(n.min(0xFFFF) as u16).to_le_bytes());
        body.extend_from_slice(&f.duration_ms.to_le_bytes());
        body.extend_from_slice(&[0; 2]);
        body.extend_from_slice(&n.to_le_bytes());
        body.extend_from_slice(&chunks);
    }

    let mut out = Vec::with_capacity(128 + body.len());
    out.extend_from_slice(&((128 + body.len()) as u32).to_le_bytes());
    out.extend_from_slice(&0xA5E0u16.to_le_bytes());
    out.extend_from_slice(&(a.frames.len() as u16).to_le_bytes());
    out.extend_from_slice(&(a.w as u16).to_le_bytes());
    out.extend_from_slice(&(a.h as u16).to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&100u16.to_le_bytes());
    out.extend_from_slice(&[0; 8]);
    out.push(0);
    out.extend_from_slice(&[0; 3]);
    out.extend_from_slice(&(colors.len().min(256) as u16).to_le_bytes());
    out.push(1);
    out.push(1);
    out.extend_from_slice(&0i16.to_le_bytes());
    out.extend_from_slice(&0i16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(&[0; 84]);
    debug_assert_eq!(out.len(), 128);
    out.extend_from_slice(&body);
    out
}

/// Обрезать картинку w×h до непрозрачной области → (x, y, w, h, пиксели).
pub fn crop(w: u32, h: u32, px: &[Rgba]) -> Option<(i32, i32, u32, u32, Vec<Rgba>)> {
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for y in 0..h {
        for x in 0..w {
            if px[(y * w + x) as usize][3] > 0 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    if x0 > x1 {
        return None;
    }
    let (cw, ch) = (x1 - x0 + 1, y1 - y0 + 1);
    let mut out = Vec::with_capacity((cw * ch) as usize);
    for y in y0..=y1 {
        for x in x0..=x1 {
            out.push(px[(y * w + x) as usize]);
        }
    }
    Some((x0 as i32, y0 as i32, cw, ch, out))
}
