//! Ввод, который видит сцена. Координаты мыши — в клетках (дробные).

#[derive(Default)]
pub struct Input {
    pub mouse: Option<(f32, f32)>,
    pub left_down: bool,
    /// клики за этот кадр
    pub clicks: Vec<(f32, f32)>,
    /// прокрутка колеса за этот кадр (вверх > 0)
    pub wheel: f32,
    /// нажатые за этот кадр символьные клавиши
    pub keys: Vec<char>,
}

impl Input {
    pub fn end_frame(&mut self) {
        self.clicks.clear();
        self.wheel = 0.0;
        self.keys.clear();
    }
}
