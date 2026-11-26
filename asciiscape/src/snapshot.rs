//! Снимок кадра в файл без окна: сцена прогоняется N секунд с фиксированным
//! шагом и рисуется в текстуру в видеопамяти. Удобно для проверки картинки и
//! превью, не трогая экран.

use crate::app::Config;
use crate::atlas;
use crate::core::Core;
use crate::renderer::Renderer;

pub struct Snap {
    pub path: String,
    pub size: (u32, u32),
    pub seconds: f32,
    /// курсор в экранных пикселях
    pub mouse: Option<(f64, f64)>,
    /// клик (молния и т.п.) за столько секунд до конца
    pub click_before_end: Option<f32>,
}

pub fn run(cfg: &Config, s: &Snap) -> Result<(), String> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::default());
    let renderer = Renderer::new(&instance, None, s.size.0, s.size.1, false);
    let font = atlas::load_font(cfg.font_path.as_deref())?;
    let mut core = Core::new(renderer, font, cfg.font_px, cfg.scene, cfg.stats, 0.0, &[]);
    core.help = cfg.hud;
    core.cursor_px = s.mouse;
    let fps = 30.0;
    let steps = (s.seconds * fps).max(1.0) as usize;
    let click_step = s.click_before_end.map(|c| steps.saturating_sub((c * fps) as usize + 1));
    for k in 0..steps {
        if Some(k) == click_step {
            core.click();
        }
        core.redraw_dt(Some(1.0 / fps));
    }
    let (w, h, rgb) = core.renderer.read_rgb().ok_or("нет кадра")?;
    let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
    out.extend_from_slice(&rgb);
    std::fs::write(&s.path, out).map_err(|e| format!("{}: {e}", s.path))?;
    Ok(())
}
