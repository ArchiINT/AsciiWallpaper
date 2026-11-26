//! Общее ядро: сцена + холст (слои) + рендер + HUD + масштаб.
//! Окно (app.rs), обои (wallpaper.rs) и снимки (snapshot.rs) лишь кормят
//! его вводом и говорят «нарисуй кадр».

use std::time::Instant;

use crate::atlas::Atlas;
use crate::color::rgb;
use crate::grid::{Canvas, Cell, Grid};
use crate::input::Input;
use crate::renderer::Renderer;
use crate::scene::{Ctx, Scene};
use crate::scenes;

pub struct Core {
    pub renderer: Renderer,
    font: fontdue::Font,
    font_px: f32,
    canvas: Canvas,
    packed: Vec<Vec<Cell>>,
    pix_packed: Vec<u32>,
    has_pixels: bool,
    scene: Box<dyn Scene>,
    pub input: Input,
    /// курсор в экранных пикселях
    pub cursor_px: Option<(f64, f64)>,
    pub paused: bool,
    pub help: bool,
    help_until: f32,
    controls: &'static [&'static str],
    t: f32,
    last: Instant,
    fps: f32,
    scene_ms: f32,
    stats: bool,
    stats_at: f32,
    frames: u32,
}

impl Core {
    pub fn new(
        renderer: Renderer,
        font: fontdue::Font,
        font_px: f32,
        scene: usize,
        stats: bool,
        show_help_secs: f32,
        controls: &'static [&'static str],
    ) -> Core {
        let mut core = Core {
            renderer,
            font,
            font_px,
            canvas: Canvas::new(),
            packed: Vec::new(),
            pix_packed: Vec::new(),
            has_pixels: false,
            scene: scenes::make(scene),
            input: Input::default(),
            cursor_px: None,
            paused: false,
            help: false,
            help_until: show_help_secs,
            controls,
            t: 0.0,
            last: Instant::now(),
            fps: 0.0,
            scene_ms: 0.0,
            stats,
            stats_at: 1.0,
            frames: 0,
        };
        core.apply_layout();
        core
    }

    /// Пересобрать атласы под слои сцены (+ верхний слой для HUD).
    fn apply_layout(&mut self) {
        let lay = self.scene.layout();
        let mut scales = lay.scales.clone();
        scales.push(1.0);
        let mut atlases: Vec<(u32, Atlas)> = Vec::new();
        let mut idx = Vec::new();
        for s in &scales {
            let key = (self.font_px * s * 10.0).round() as u32;
            match atlases.iter().position(|(k, _)| *k == key) {
                Some(p) => idx.push(p),
                None => {
                    atlases.push((key, Atlas::new(&self.font, self.font_px * s)));
                    idx.push(atlases.len() - 1);
                }
            }
        }
        let refs: Vec<&Atlas> = idx.iter().map(|&p| &atlases[p].1).collect();
        let base_w = refs[0].cell_w as f32;
        let pixel = lay.pixel.map(|(after, frac)| (after, (base_w * frac).round().max(1.0)));
        self.has_pixels = pixel.is_some();
        self.renderer.set_layers(&refs, pixel);
        self.canvas = Canvas::new();
    }

    pub fn set_font_px(&mut self, px: f32) {
        let px = px.clamp(3.0, 96.0);
        if (px - self.font_px).abs() < 0.01 {
            return;
        }
        self.font_px = px;
        self.apply_layout();
    }

    pub fn zoom(&mut self, dir: f32) {
        self.set_font_px(self.font_px * 1.12f32.powf(dir));
    }

    pub fn set_scene(&mut self, i: usize) {
        if i < scenes::NAMES.len() {
            self.scene = scenes::make(i);
            self.apply_layout();
        }
    }

    pub fn toggle_help(&mut self) {
        self.help = !self.help;
        self.help_until = 0.0;
    }

    /// Курсор в клетках основного слоя (0).
    pub fn cursor_cells(&self) -> Option<(f32, f32)> {
        let (cw, ch) = self.renderer.cell(0);
        self.cursor_px.map(|(x, y)| (x as f32 / cw as f32, y as f32 / ch as f32))
    }

    pub fn click(&mut self) {
        if let Some(p) = self.cursor_cells() {
            self.input.clicks.push(p);
        }
    }

    pub fn resize(&mut self, w: u32, h: u32) {
        self.renderer.resize(w, h);
    }

    pub fn reset_clock(&mut self) {
        self.last = Instant::now();
    }

    pub fn redraw(&mut self) {
        self.redraw_dt(None);
    }

    /// fixed_dt — для снимков: шаг времени задан, а не по часам.
    pub fn redraw_dt(&mut self, fixed_dt: Option<f32>) {
        let now = Instant::now();
        let dt = fixed_dt.unwrap_or_else(|| (now - self.last).as_secs_f32().min(0.1));
        self.last = now;
        if !self.paused {
            self.t += dt;
        }

        let n = self.renderer.layer_count();
        self.canvas.layers.resize_with(n, Grid::new);
        self.canvas.cells.resize(n, (1.0, 1.0));
        for i in 0..n {
            let (gw, gh) = self.renderer.grid_size(i);
            let (cw, ch) = self.renderer.cell(i);
            self.canvas.layers[i].resize(gw, gh);
            self.canvas.cells[i] = (cw as f32, ch as f32);
            if i > 0 {
                self.canvas.layers[i].clear_transparent();
            }
        }
        if let Some((pw, ph, size)) = self.renderer.pixel_size() {
            self.canvas.pix.resize(pw, ph, size);
            self.canvas.pix.clear();
        }
        let (gw, gh) = (self.canvas.layers[0].w, self.canvas.layers[0].h);
        if gw == 0 || gh == 0 {
            return;
        }
        self.input.mouse = self.cursor_cells();

        let t0 = Instant::now();
        let ctx = Ctx { t: self.t, dt: if self.paused { 0.0 } else { dt }, input: &self.input };
        self.scene.frame(&mut self.canvas, &ctx);
        let ms = t0.elapsed().as_secs_f32() * 1000.0;
        self.scene_ms = self.scene_ms * 0.9 + ms * 0.1;
        self.fps = self.fps * 0.9 + (1.0 / dt.max(1e-4)) * 0.1;
        self.frames += 1;
        let cells: usize = self.canvas.layers[..n - 1].iter().map(|g| g.w * g.h).sum();
        if self.stats && self.t >= self.stats_at {
            println!(
                "{}x{} = {:>7} клеток ({} слоя) | {:>3} кадров/с | сцена {:5.2} мс | шрифт {:.1}px",
                gw,
                gh,
                cells,
                n - 1,
                self.frames,
                self.scene_ms,
                self.font_px
            );
            self.frames = 0;
            self.stats_at = self.t + 1.0;
        }

        // HUD — на своём верхнем слое
        let hud = &mut self.canvas.layers[n - 1];
        if self.help || self.t < self.help_until {
            let mut lines = vec![
                format!("asciiscape — {}", self.scene.name()),
                format!("{}×{} = {} клеток   {:.0} fps   сцена {:.1} мс", gw, gh, cells, self.fps, self.scene_ms),
            ];
            lines.extend(self.controls.iter().map(|s| s.to_string()));
            lines.extend(self.scene.help().iter().map(|s| s.to_string()));
            let width = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0) + 2;
            for (k, l) in lines.iter().enumerate() {
                let s = format!(" {l:<width$}");
                hud.text(1, 1 + k as i32, &s, rgb(0.85, 0.85, 0.95), Some(rgb(0.03, 0.03, 0.06)));
            }
        } else if self.paused {
            hud.text(1, 1, "  ПАУЗА  ", rgb(1.0, 1.0, 1.0), Some(rgb(0.2, 0.0, 0.1)));
        }

        self.packed.resize_with(n, Vec::new);
        for i in 0..n {
            self.canvas.layers[i].pack_into(&mut self.packed[i]);
        }
        let layers: Vec<(&[Cell], u32, u32)> = (0..n)
            .map(|i| (self.packed[i].as_slice(), self.canvas.layers[i].w as u32, self.canvas.layers[i].h as u32))
            .collect();
        let pixels = if self.has_pixels {
            self.canvas.pix.pack_into(&mut self.pix_packed);
            Some(self.pix_packed.as_slice())
        } else {
            None
        };
        match self.renderer.render(&layers, pixels) {
            Ok(()) => {}
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => self.renderer.reconfigure(),
            Err(wgpu::SurfaceError::OutOfMemory) => panic!("GPU: нехватка памяти"),
            Err(e) => eprintln!("кадр пропущен: {e:?}"),
        }
        self.input.end_frame();
    }
}
