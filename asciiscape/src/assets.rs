//! Ассеты-спрайты из `assets/sprites.txt` (формат описан в самом файле).
//! Файл вшивается в бинарник при сборке; разбор — один раз при первом
//! обращении. Для каждого кадра сразу строится зеркальная копия.

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::glyphs::gi;

#[derive(Clone, Copy)]
pub struct CellSpec {
    pub dx: i32,
    pub dy: i32,
    /// 0 — без символа (только заливка)
    pub glyph: u32,
    pub role: u8,
}

pub struct Frame {
    pub w: i32,
    pub h: i32,
    pub cells: Vec<CellSpec>,
}

pub struct Sprite {
    right: Vec<Frame>,
    left: Vec<Frame>,
}

impl Sprite {
    /// dir < 0 — смотрит влево
    pub fn frame(&self, dir: i32, i: usize) -> &Frame {
        let v = if dir < 0 { &self.left } else { &self.right };
        &v[i % v.len()]
    }
}

pub struct Assets {
    map: HashMap<String, Sprite>,
}

impl Assets {
    pub fn get(&self, name: &str) -> &Sprite {
        self.map.get(name).unwrap_or_else(|| panic!("нет ассета «{name}» в assets/sprites.txt"))
    }
}

pub fn assets() -> &'static Assets {
    static A: OnceLock<Assets> = OnceLock::new();
    A.get_or_init(|| parse(include_str!("../assets/sprites.txt")))
}

fn mirror(c: char) -> char {
    match c {
        '/' => '\\',
        '\\' => '/',
        '(' => ')',
        ')' => '(',
        '<' => '>',
        '>' => '<',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '▌' => '▐',
        '▐' => '▌',
        '╱' => '╲',
        '╲' => '╱',
        _ => c,
    }
}

type RawFrame = (Vec<Vec<char>>, Vec<Vec<char>>);

fn parse(src: &str) -> Assets {
    enum Mode {
        Outside,
        Art,
        Keys,
    }
    let mut map = HashMap::new();
    let mut name: Option<String> = None;
    let mut frames: Vec<RawFrame> = Vec::new();
    let mut mode = Mode::Outside;
    for line in src.lines() {
        let row = line.trim_end();
        let word = row.trim();
        if let Some(n) = word.strip_prefix("sprite ") {
            name = Some(n.trim().to_string());
            frames.clear();
            mode = Mode::Outside;
            continue;
        }
        match word {
            "frame" => {
                frames.push((Vec::new(), Vec::new()));
                mode = Mode::Art;
                continue;
            }
            "keys" => {
                mode = Mode::Keys;
                continue;
            }
            "end" => {
                if let Some(n) = name.take() {
                    map.insert(n, build(&frames));
                }
                frames.clear();
                mode = Mode::Outside;
                continue;
            }
            _ => {}
        }
        match mode {
            Mode::Outside => {} // комментарии и пустые строки между спрайтами
            Mode::Art => frames.last_mut().unwrap().0.push(row.chars().collect()),
            Mode::Keys => frames.last_mut().unwrap().1.push(row.chars().collect()),
        }
    }
    Assets { map }
}

fn build(frames: &[RawFrame]) -> Sprite {
    // одна ширина на все кадры — иначе при смене кадра фигура «прыгает»
    let w = frames.iter().flat_map(|(a, k)| a.iter().chain(k.iter())).map(|r| r.len()).max().unwrap_or(1) as i32;
    let mut right = Vec::new();
    let mut left = Vec::new();
    for (art, keys) in frames {
        let h = art.len().max(keys.len());
        let (mut r, mut l) = (Vec::new(), Vec::new());
        for dy in 0..h {
            let arow = art.get(dy);
            let krow = keys.get(dy);
            let n = arow.map_or(0, |v| v.len()).max(krow.map_or(0, |v| v.len()));
            for dx in 0..n {
                let a = arow.and_then(|v| v.get(dx)).copied().unwrap_or(' ');
                let k = krow.and_then(|v| v.get(dx)).copied().unwrap_or(' ');
                if a == ' ' && k == ' ' {
                    continue;
                }
                let role = if k == ' ' { b'b' } else { k as u8 };
                let (gr, gl) = if a == ' ' { (0, 0) } else { (gi(a), gi(mirror(a))) };
                r.push(CellSpec { dx: dx as i32, dy: dy as i32, glyph: gr, role });
                l.push(CellSpec { dx: w - 1 - dx as i32, dy: dy as i32, glyph: gl, role });
            }
        }
        right.push(Frame { w, h: h as i32, cells: r });
        left.push(Frame { w, h: h as i32, cells: l });
    }
    Sprite { right, left }
}
