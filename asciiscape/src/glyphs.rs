//! Набор символов атласа и быстрый перевод `char` → индекс глифа.
//! Порядок: печатный ASCII (95 шт.), затем EXTRA, затем кириллица.

pub const EXTRA: &[char] = &[
    '█', '▀', '▄', '▌', '▐', '░', '▒', '▓', '▁', '─', '│', '╱', '╲', '▪', '■', '•', '·', '¦', '≈', '°',
    '…', '†', '┼', '●', '○', '×', '←', '→', '—', '▲', '◆', '◊', '¥', '∩',
];

const CYR_START: u32 = 0x410; // А
const CYR_END: u32 = 0x44F; // я

pub fn all_chars() -> Vec<char> {
    let mut v: Vec<char> = (32u8..127).map(|b| b as char).collect();
    v.extend_from_slice(EXTRA);
    v.extend((CYR_START..=CYR_END).filter_map(char::from_u32));
    v.push('Ё');
    v.push('ё');
    v.extend((BRAILLE..BRAILLE + 256).filter_map(char::from_u32));
    v
}

const BRAILLE: u32 = 0x2800;

/// Символ Брайля по маске точек (2×4). Биты: 0..2 — левая колонка сверху вниз,
/// 3..5 — правая колонка, 6 — левая нижняя, 7 — правая нижняя.
#[inline]
pub fn braille(bits: u8) -> u32 {
    95 + EXTRA.len() as u32 + (CYR_END - CYR_START + 1) + 2 + bits as u32
}

/// Маска Брайля по точке (колонка 0..2, строка 0..4).
#[inline]
pub fn braille_bit(col: u32, row: u32) -> u8 {
    match (col, row) {
        (0, 3) => 1 << 6,
        (1, 3) => 1 << 7,
        (0, r) => 1 << r,
        (_, r) => 1 << (3 + r),
    }
}

/// Индекс глифа; неизвестный символ превращается в '?'.
#[inline]
pub fn gi(c: char) -> u32 {
    let u = c as u32;
    if (32..127).contains(&u) {
        return u - 32;
    }
    let base = 95 + EXTRA.len() as u32;
    if (CYR_START..=CYR_END).contains(&u) {
        return base + (u - CYR_START);
    }
    let after = base + (CYR_END - CYR_START + 1);
    if (BRAILLE..BRAILLE + 256).contains(&u) {
        return braille((u - BRAILLE) as u8);
    }
    match c {
        'Ё' => after,
        'ё' => after + 1,
        _ => EXTRA
            .iter()
            .position(|&e| e == c)
            .map(|p| 95 + p as u32)
            .unwrap_or('?' as u32 - 32),
    }
}
