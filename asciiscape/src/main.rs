mod app;
mod ase;
mod assets;
mod atlas;
mod color;
mod core;
mod fx;
mod glyphs;
mod grid;
mod hypr;
mod input;
mod noise;
mod renderer;
mod scene;
mod scenes;
mod snapshot;
mod wallpaper;

const USAGE: &str = "\
asciiscape — ASCII-миры на GPU

использование: asciiscape [сцена] [опции]
  сцены:            city (по умолчанию), fantasy, plasma, gallery
  --font-size N     размер шрифта, px (по умолчанию 14)
  --font PATH       путь к .ttf
  --fps N           ограничение FPS (по умолчанию 60, в режиме обоев 30)
  -w, --wallpaper   режим обоев Hyprland/wlroots (слой под всеми окнами)
  --hud             в режиме обоев показывать FPS и число клеток
  --snapshot F.ppm  без окна: прогнать сцену и сохранить кадр в файл
     --size WxH --time СЕК --mouse X,Y --click СЕК_ДО_КОНЦА
  -f, --fullscreen  на весь экран
  --stats           раз в секунду печатать клетки / FPS / время сцены

asciiscape export-sprites [--force] [ПАПКА]
  выгрузить персонажей в файлы Aseprite (по умолчанию assets/sprites);
  существующие файлы не перезаписываются без --force
";

fn main() {
    let mut cfg = app::Config {
        scene: 0,
        font_px: 14.0,
        font_path: None,
        fps: None,
        fullscreen: false,
        stats: false,
        wallpaper: false,
        hud: false,
    };
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if argv.first().map(String::as_str) == Some("export-sprites") {
        let force = argv.iter().any(|a| a == "--force");
        let dir = argv[1..]
            .iter()
            .find(|a| !a.starts_with("--"))
            .map(std::path::PathBuf::from)
            .unwrap_or_else(scenes::sprites::default_dir);
        match scenes::sprites::export(&dir, force) {
            Ok(files) if files.is_empty() => {
                println!("всё уже есть в {} (перезаписать: --force)", dir.display())
            }
            Ok(files) => {
                for f in files {
                    println!("записан {f}");
                }
            }
            Err(e) => {
                eprintln!("asciiscape: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    let mut snap: Option<snapshot::Snap> = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--font-size" => cfg.font_px = args.next().and_then(|v| v.parse().ok()).unwrap_or(14.0),
            "--font" => cfg.font_path = args.next(),
            "--fps" => cfg.fps = args.next().and_then(|v| v.parse().ok()),
            "-f" | "--fullscreen" => cfg.fullscreen = true,
            "--stats" => cfg.stats = true,
            "-w" | "--wallpaper" => cfg.wallpaper = true,
            "--hud" => cfg.hud = true,
            "--snapshot" => {
                snap = Some(snapshot::Snap {
                    path: args.next().unwrap_or_else(|| "snapshot.ppm".into()),
                    size: (1920, 1080),
                    seconds: 5.0,
                    mouse: None,
                    click_before_end: None,
                })
            }
            "--size" => {
                if let (Some(s), Some(v)) = (snap.as_mut(), args.next()) {
                    if let Some((w, h)) = v.split_once('x') {
                        s.size = (w.parse().unwrap_or(1920), h.parse().unwrap_or(1080));
                    }
                }
            }
            "--time" => {
                if let (Some(s), Some(v)) = (snap.as_mut(), args.next()) {
                    s.seconds = v.parse().unwrap_or(5.0);
                }
            }
            "--mouse" => {
                if let (Some(s), Some(v)) = (snap.as_mut(), args.next()) {
                    if let Some((x, y)) = v.split_once(',') {
                        s.mouse = Some((x.parse().unwrap_or(0.0), y.parse().unwrap_or(0.0)));
                    }
                }
            }
            "--click" => {
                if let (Some(s), Some(v)) = (snap.as_mut(), args.next()) {
                    s.click_before_end = v.parse().ok();
                }
            }
            "-h" | "--help" => {
                print!("{USAGE}");
                return;
            }
            name => match scenes::index_of(name) {
                Some(i) => cfg.scene = i,
                None => {
                    eprintln!("неизвестный аргумент: {name}\n\n{USAGE}");
                    std::process::exit(2);
                }
            },
        }
    }
    if let Some(s) = snap {
        if let Err(e) = snapshot::run(&cfg, &s) {
            eprintln!("asciiscape: {e}");
            std::process::exit(1);
        }
        return;
    }
    if cfg.wallpaper {
        if let Err(e) = wallpaper::run(cfg) {
            eprintln!("asciiscape: {e}");
            std::process::exit(1);
        }
        return;
    }
    let el = winit::event_loop::EventLoop::new().expect("event loop");
    let mut app = app::App::new(cfg);
    el.run_app(&mut app).expect("ошибка цикла событий");
}
