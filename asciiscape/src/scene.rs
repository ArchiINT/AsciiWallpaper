use crate::grid::Canvas;
use crate::input::Input;

pub struct Ctx<'a> {
    /// время сцены, с (стоит на паузе)
    pub t: f32,
    /// шаг кадра, с (0 на паузе)
    pub dt: f32,
    /// мышь — в клетках слоя 0
    pub input: &'a Input,
}

/// Из чего состоит картинка сцены.
pub struct Layout {
    /// масштабы слоёв символов снизу вверх (1.0 — обычный размер шрифта)
    pub scales: Vec<f32>,
    /// пиксельный слой: (рисовать поверх слоя №, размер пикселя в долях ширины клетки слоя 0)
    pub pixel: Option<(usize, f32)>,
}

impl Default for Layout {
    fn default() -> Layout {
        Layout { scales: vec![1.0], pixel: None }
    }
}

/// Сцена сама следит за размером слоёв: при ресайзе она должна
/// *дорисовать* мир (чанки), а не пересоздать его.
pub trait Scene {
    fn name(&self) -> &'static str;
    fn help(&self) -> &'static [&'static str] {
        &[]
    }
    fn layout(&self) -> Layout {
        Layout::default()
    }
    /// Слои 1.. и пиксели приходят очищенными (прозрачными); слой 0 сцена заполняет сама.
    fn frame(&mut self, c: &mut Canvas, cx: &Ctx);
}
