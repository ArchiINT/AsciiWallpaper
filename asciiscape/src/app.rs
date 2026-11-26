//! Режим окна (winit): для разработки и просто посмотреть.

use std::sync::Arc;
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{Fullscreen, Window, WindowId};

use crate::atlas;
use crate::core::Core;
use crate::renderer::Renderer;

pub struct Config {
    pub scene: usize,
    pub font_px: f32,
    pub font_path: Option<String>,
    pub fps: Option<f32>,
    pub fullscreen: bool,
    pub stats: bool,
    pub wallpaper: bool,
    pub hud: bool,
}

const CONTROLS: &[&str] = &[
    "Ctrl+колесо или +/- — масштаб   1-9 — сцена   f — полный экран",
    "space — пауза   h — эта подсказка   q/Esc — выход",
];

pub struct App {
    cfg: Config,
    run: Option<Running>,
}

impl App {
    pub fn new(cfg: Config) -> App {
        App { cfg, run: None }
    }
}

struct Running {
    window: Arc<Window>,
    core: Core,
    mods: ModifiersState,
    next_frame: Instant,
    frame_dt: Duration,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.run.is_some() {
            return;
        }
        let mut attrs = Window::default_attributes().with_title("asciiscape");
        if self.cfg.fullscreen {
            attrs = attrs.with_fullscreen(Some(Fullscreen::Borderless(None)));
        }
        let window = Arc::new(el.create_window(attrs).expect("не удалось создать окно"));
        let font = atlas::load_font(self.cfg.font_path.as_deref()).unwrap_or_else(|e| {
            eprintln!("{e}");
            std::process::exit(1)
        });
        let font_px = self.cfg.font_px * window.scale_factor() as f32;
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::default());
        let surface = instance.create_surface(window.clone()).expect("не удалось создать surface");
        let size = window.inner_size();
        let renderer = Renderer::new(&instance, Some(surface), size.width, size.height, true);
        let core = Core::new(renderer, font, font_px, self.cfg.scene, self.cfg.stats, 6.0, CONTROLS);
        let fps = self.cfg.fps.unwrap_or(60.0).max(1.0);
        self.run = Some(Running {
            window,
            core,
            mods: ModifiersState::empty(),
            next_frame: Instant::now(),
            frame_dt: Duration::from_secs_f32(1.0 / fps),
        });
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(r) = self.run.as_mut() else { return };
        let core = &mut r.core;
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(s) => {
                core.resize(s.width, s.height);
                r.window.request_redraw();
            }
            WindowEvent::CursorMoved { position, .. } => core.cursor_px = Some((position.x, position.y)),
            WindowEvent::CursorLeft { .. } => core.cursor_px = None,
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                core.input.left_down = state == ElementState::Pressed;
                if state == ElementState::Pressed {
                    core.click();
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let d = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => (p.y / 40.0) as f32,
                };
                if r.mods.control_key() {
                    core.zoom(d.signum());
                } else {
                    core.input.wheel += d;
                }
            }
            WindowEvent::ModifiersChanged(m) => r.mods = m.state(),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                match &event.logical_key {
                    Key::Named(NamedKey::Escape) => el.exit(),
                    Key::Named(NamedKey::Space) => core.paused = !core.paused,
                    Key::Character(s) => {
                        for c in s.chars() {
                            match c {
                                'q' => el.exit(),
                                '+' | '=' => core.zoom(1.0),
                                '-' => core.zoom(-1.0),
                                'h' => core.toggle_help(),
                                'f' => {
                                    let fs = match r.window.fullscreen() {
                                        Some(_) => None,
                                        None => Some(Fullscreen::Borderless(None)),
                                    };
                                    r.window.set_fullscreen(fs);
                                }
                                '1'..='9' => core.set_scene(c as usize - '1' as usize),
                                _ => core.input.keys.push(c),
                            }
                        }
                    }
                    _ => {}
                }
            }
            WindowEvent::RedrawRequested => core.redraw(),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if let Some(r) = self.run.as_mut() {
            let now = Instant::now();
            if now >= r.next_frame {
                r.window.request_redraw();
                r.next_frame += r.frame_dt;
                if r.next_frame < now {
                    r.next_frame = now + r.frame_dt;
                }
            }
            el.set_control_flow(ControlFlow::WaitUntil(r.next_frame));
        }
    }
}
