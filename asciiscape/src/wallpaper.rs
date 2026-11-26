//! Режим обоев: поверхность wlr-layer-shell на слое Background, растянутая
//! на весь монитор, под всеми окнами.
//!
//! * Мышь над пустым рабочим столом приходит обычными Wayland-событиями
//!   (клики и колесо работают).
//! * Когда курсор над окнами, его позицию берём из IPC Hyprland, так что
//!   свет фонаря и зонт следуют за мышью везде.
//! * Если на рабочем столе полноэкранное окно, рендер почти останавливается
//!   (1 кадр/с), чтобы не жечь батарею.

use std::os::fd::AsRawFd;
use std::ptr::NonNull;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use raw_window_handle::{RawDisplayHandle, RawWindowHandle, WaylandDisplayHandle, WaylandWindowHandle};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    delegate_compositor, delegate_layer, delegate_output, delegate_pointer, delegate_registry, delegate_seat,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        pointer::{PointerEvent, PointerEventKind, PointerHandler},
        Capability, SeatHandler, SeatState,
    },
    shell::{
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
        WaylandSurface,
    },
};
use wayland_client::{
    globals::registry_queue_init,
    protocol::{wl_output, wl_pointer, wl_seat, wl_surface},
    Connection, Proxy, QueueHandle,
};

use crate::app::Config;
use crate::atlas;
use crate::core::Core;
use crate::hypr::{self, HyprState};
use crate::renderer::Renderer;

const BTN_LEFT: u32 = 0x110;

struct Wallpaper {
    registry: RegistryState,
    outputs: OutputState,
    seats: SeatState,
    _compositor: CompositorState,
    layer: LayerSurface,
    pointer: Option<wl_pointer::WlPointer>,
    conn: Connection,
    instance: wgpu::Instance,
    font: Option<fontdue::Font>,
    cfg_scene: usize,
    cfg_font_px: f32,
    cfg_stats: bool,
    cfg_hud: bool,
    core: Option<Core>,
    /// логический размер поверхности
    size: (u32, u32),
    scale: i32,
    output: Option<wl_output::WlOutput>,
    pointer_inside: bool,
    hypr: Option<Arc<Mutex<HyprState>>>,
    exit: bool,
}

impl Wallpaper {
    fn physical(&self) -> (u32, u32) {
        (self.size.0 * self.scale as u32, self.size.1 * self.scale as u32)
    }

    fn create_core(&mut self) {
        let display = NonNull::new(self.conn.backend().display_ptr() as *mut _).expect("нет wl_display");
        let surf = NonNull::new(self.layer.wl_surface().id().as_ptr() as *mut _).expect("нет wl_surface");
        let surface = unsafe {
            self.instance
                .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                    raw_display_handle: RawDisplayHandle::Wayland(WaylandDisplayHandle::new(display)),
                    raw_window_handle: RawWindowHandle::Wayland(WaylandWindowHandle::new(surf)),
                })
                .expect("не удалось создать wgpu surface")
        };
        let font = self.font.take().expect("шрифт уже использован");
        let font_px = self.cfg_font_px * self.scale as f32;
        let (w, h) = self.physical();
        // без vsync: темп задаём сами (--fps), а FIFO на скрытой поверхности может зависнуть
        let renderer = Renderer::new(&self.instance, Some(surface), w, h, false);
        let mut core = Core::new(renderer, font, font_px, self.cfg_scene, self.cfg_stats, 0.0, &[]);
        core.help = self.cfg_hud;
        self.core = Some(core);
    }

    /// Курсор из IPC Hyprland → пиксели нашей поверхности.
    fn cursor_from_ipc(&self, global: (f64, f64)) -> Option<(f64, f64)> {
        let (ox, oy) = match &self.output {
            Some(o) => self.outputs.info(o).and_then(|i| i.logical_position).unwrap_or((0, 0)),
            None => self.outputs.outputs().next().and_then(|o| self.outputs.info(&o)?.logical_position).unwrap_or((0, 0)),
        };
        let (x, y) = (global.0 - ox as f64, global.1 - oy as f64);
        let (w, h) = (self.size.0 as f64, self.size.1 as f64);
        if x < 0.0 || y < 0.0 || x >= w || y >= h {
            return None; // курсор на другом мониторе
        }
        let s = self.scale as f64;
        Some((x * s, y * s))
    }

    /// Один кадр. Возвращает true, если обои сейчас скрыты (можно спать дольше).
    fn tick(&mut self) -> bool {
        let hy = self.hypr.as_ref().map(|h| *h.lock().unwrap());
        let hidden = hy.map(|h| h.fullscreen).unwrap_or(false);
        if !self.pointer_inside {
            if let Some(c) = hy.and_then(|h| h.cursor) {
                let px = self.cursor_from_ipc(c);
                if let Some(core) = self.core.as_mut() {
                    core.cursor_px = px;
                }
            }
        }
        if let Some(core) = self.core.as_mut() {
            core.redraw();
        }
        hidden
    }
}

pub fn run(cfg: Config) -> Result<(), String> {
    let conn = Connection::connect_to_env().map_err(|e| format!("нет Wayland-сессии: {e}"))?;
    let (globals, mut queue) = registry_queue_init(&conn).map_err(|e| format!("реестр Wayland: {e}"))?;
    let qh = queue.handle();
    let compositor = CompositorState::bind(&globals, &qh).map_err(|e| format!("wl_compositor: {e}"))?;
    let layer_shell =
        LayerShell::bind(&globals, &qh).map_err(|_| "композитор не поддерживает wlr-layer-shell".to_string())?;

    let surface = compositor.create_surface(&qh);
    let layer = layer_shell.create_layer_surface(&qh, surface, Layer::Background, Some("asciiscape"), None);
    layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
    layer.set_exclusive_zone(-1);
    layer.set_keyboard_interactivity(KeyboardInteractivity::None);
    layer.set_size(0, 0);
    layer.commit();

    let font = atlas::load_font(cfg.font_path.as_deref())?;
    let fps = cfg.fps.unwrap_or(30.0).max(1.0);
    let mut st = Wallpaper {
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        seats: SeatState::new(&globals, &qh),
        _compositor: compositor,
        layer,
        pointer: None,
        conn: conn.clone(),
        instance: wgpu::Instance::new(wgpu::InstanceDescriptor::default()),
        font: Some(font),
        cfg_scene: cfg.scene,
        cfg_font_px: cfg.font_px,
        cfg_stats: cfg.stats,
        cfg_hud: cfg.hud,
        core: None,
        size: (0, 0),
        scale: 1,
        output: None,
        pointer_inside: false,
        hypr: hypr::spawn(fps * 2.0),
        exit: false,
    };
    if st.hypr.is_none() {
        eprintln!("asciiscape: IPC Hyprland недоступен — курсор будет виден только над рабочим столом");
    }

    let frame_dt = Duration::from_secs_f32(1.0 / fps);
    let hidden_dt = Duration::from_secs(1);
    let mut next = Instant::now();
    let mut was_hidden = false;
    while !st.exit {
        queue.dispatch_pending(&mut st).map_err(|e| format!("Wayland: {e}"))?;
        queue.flush().map_err(|e| format!("Wayland: {e}"))?;
        // ждём события Wayland, но не дольше, чем до следующего кадра
        if let Some(guard) = queue.prepare_read() {
            let timeout = next.saturating_duration_since(Instant::now());
            let mut pfd = libc::pollfd { fd: guard.connection_fd().as_raw_fd(), events: libc::POLLIN, revents: 0 };
            let ms = timeout.as_millis().min(1000) as libc::c_int;
            let ready = unsafe { libc::poll(&mut pfd, 1, ms) };
            if ready > 0 {
                guard.read().map_err(|e| format!("Wayland: {e}"))?;
            }
        }
        queue.dispatch_pending(&mut st).map_err(|e| format!("Wayland: {e}"))?;

        let now = Instant::now();
        if now >= next && st.core.is_some() {
            let hidden = st.tick();
            if was_hidden && !hidden {
                if let Some(c) = st.core.as_mut() {
                    c.reset_clock();
                }
            }
            was_hidden = hidden;
            let step = if hidden { hidden_dt } else { frame_dt };
            next += step;
            if next < now {
                next = now + step;
            }
        } else if st.core.is_none() {
            next = now + frame_dt;
        }
    }
    Ok(())
}

// ─────────────────────────────── обработчики ──────────────────────────────

impl CompositorHandler for Wallpaper {
    fn scale_factor_changed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        new_factor: i32,
    ) {
        let new_factor = new_factor.max(1);
        if new_factor == self.scale {
            return;
        }
        self.scale = new_factor;
        self.layer.wl_surface().set_buffer_scale(new_factor);
        let (w, h) = self.physical();
        let px = self.cfg_font_px * new_factor as f32;
        if let Some(core) = self.core.as_mut() {
            core.resize(w, h);
            core.set_font_px(px);
        }
    }

    fn transform_changed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _new_transform: wl_output::Transform,
    ) {
    }

    fn frame(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, _surface: &wl_surface::WlSurface, _time: u32) {}

    fn surface_enter(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        output: &wl_output::WlOutput,
    ) {
        self.output = Some(output.clone());
    }

    fn surface_leave(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _output: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for Wallpaper {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }
    fn new_output(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, _output: wl_output::WlOutput) {}
    fn update_output(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, _output: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, _output: wl_output::WlOutput) {}
}

impl LayerShellHandler for Wallpaper {
    fn closed(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, _layer: &LayerSurface) {
        self.exit = true;
    }

    fn configure(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _serial: u32,
    ) {
        let (w, h) = configure.new_size;
        self.size = (w.max(1), h.max(1));
        if self.core.is_none() {
            self.create_core();
        } else {
            let (pw, ph) = self.physical();
            if let Some(core) = self.core.as_mut() {
                core.resize(pw, ph);
            }
        }
    }
}

impl SeatHandler for Wallpaper {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }
    fn new_seat(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, _seat: wl_seat::WlSeat) {}
    fn new_capability(
        &mut self,
        _conn: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer && self.pointer.is_none() {
            self.pointer = self.seats.get_pointer(qh, &seat).ok();
        }
    }
    fn remove_capability(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer {
            if let Some(p) = self.pointer.take() {
                p.release();
            }
        }
    }
    fn remove_seat(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, _seat: wl_seat::WlSeat) {}
}

impl PointerHandler for Wallpaper {
    fn pointer_frame(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _pointer: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        let s = self.scale as f64;
        for e in events {
            if &e.surface != self.layer.wl_surface() {
                continue;
            }
            let Some(core) = self.core.as_mut() else { continue };
            let pos = (e.position.0 * s, e.position.1 * s);
            match e.kind {
                PointerEventKind::Enter { .. } => {
                    self.pointer_inside = true;
                    core.cursor_px = Some(pos);
                }
                PointerEventKind::Leave { .. } => self.pointer_inside = false,
                PointerEventKind::Motion { .. } => core.cursor_px = Some(pos),
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    core.input.left_down = true;
                    core.click();
                }
                PointerEventKind::Release { button, .. } if button == BTN_LEFT => core.input.left_down = false,
                PointerEventKind::Axis { vertical, .. } => core.input.wheel -= (vertical.absolute / 15.0) as f32,
                _ => {}
            }
        }
    }
}

impl ProvidesRegistryState for Wallpaper {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}

delegate_compositor!(Wallpaper);
delegate_output!(Wallpaper);
delegate_layer!(Wallpaper);
delegate_seat!(Wallpaper);
delegate_pointer!(Wallpaper);
delegate_registry!(Wallpaper);
