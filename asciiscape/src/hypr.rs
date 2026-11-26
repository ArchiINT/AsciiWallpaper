//! IPC Hyprland: позиция курсора поверх окон и «есть ли полноэкранное окно».
//! Фоновый поток опрашивает сокет и складывает результат в общую структуру,
//! так что рендер никогда не ждёт IPC.

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Default, Clone, Copy)]
pub struct HyprState {
    /// курсор в глобальных логических координатах
    pub cursor: Option<(f64, f64)>,
    /// на активном рабочем столе есть полноэкранное окно → обои не видно
    pub fullscreen: bool,
}

fn request(path: &str, cmd: &str) -> Option<String> {
    let mut s = UnixStream::connect(path).ok()?;
    s.set_read_timeout(Some(Duration::from_millis(200))).ok()?;
    s.write_all(cmd.as_bytes()).ok()?;
    let mut out = String::new();
    s.read_to_string(&mut out).ok()?;
    Some(out)
}

fn parse_cursor(s: &str) -> Option<(f64, f64)> {
    let (x, y) = s.trim().split_once(',')?;
    Some((x.trim().parse().ok()?, y.trim().parse().ok()?))
}

/// None — если мы не под Hyprland.
pub fn spawn(poll_hz: f32) -> Option<Arc<Mutex<HyprState>>> {
    let sig = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok()?;
    let rt = std::env::var("XDG_RUNTIME_DIR").ok()?;
    let path = format!("{rt}/hypr/{sig}/.socket.sock");
    request(&path, "cursorpos")?;
    let shared = Arc::new(Mutex::new(HyprState::default()));
    let out = shared.clone();
    let period = Duration::from_secs_f32(1.0 / poll_hz.max(1.0));
    std::thread::Builder::new()
        .name("hypr-ipc".into())
        .spawn(move || {
            let mut tick = 0u32;
            loop {
                let cursor = request(&path, "cursorpos").and_then(|r| parse_cursor(&r));
                let mut st = *out.lock().unwrap();
                st.cursor = cursor;
                if tick % 8 == 0 {
                    if let Some(r) = request(&path, "j/activeworkspace") {
                        st.fullscreen = r.replace(' ', "").contains("\"hasfullscreen\":true");
                    }
                }
                *out.lock().unwrap() = st;
                tick = tick.wrapping_add(1);
                std::thread::sleep(period);
            }
        })
        .ok()?;
    Some(shared)
}
