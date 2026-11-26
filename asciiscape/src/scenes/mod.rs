pub mod city;
pub mod fantasy;
pub mod gallery;
pub mod plasma;
pub mod rig;
pub mod sprites;

use crate::scene::Scene;

pub const NAMES: [&str; 4] = ["city", "fantasy", "plasma", "gallery"];

pub fn make(i: usize) -> Box<dyn Scene> {
    match i {
        1 => Box::new(fantasy::Fantasy::new()),
        2 => Box::new(plasma::Plasma::new()),
        3 => Box::new(gallery::Gallery::new()),
        _ => Box::new(city::City::new()),
    }
}

pub fn index_of(name: &str) -> Option<usize> {
    NAMES.iter().position(|&n| n == name)
}
