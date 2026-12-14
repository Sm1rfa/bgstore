//! Desktop simulator: shows the e-reader screen in a window. The mouse is your finger.
//! Apps are installed into a simulated reader folder (`--root`), not onto the PC itself.
//!
//! Usage: bgstore [--size 1072x1448] [--scale 0.6] [--lang en|bg] [--root DIR]
//!                [--catalog URL|FILE] [--trust-key HEX] [--model NAME] [--firmware VER]
//!                [--glibc VER] [--missing FUNCTION]...
//!        bgstore --shots DIR      (no window: walk through the screens and save PNGs)

use crate::app::{App, Config, Input, Key, Refresh};
use crate::gesture::{Gesture, Tracker};
use crate::i18n::Lang;
use bgstore_core::compat::Device;
use bgstore_core::install::Layout;
use bgstore_core::version::Version;
use minifb::{KeyRepeat, MouseButton, MouseMode, ScaleMode, Window, WindowOptions};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

struct Args {
    w: i32,
    h: i32,
    scale: f32,
    lang: Lang,
    root: Option<PathBuf>,
    catalog: Option<String>,
    keys: Vec<String>,
    model: String,
    firmware: String,
    glibc: String,
    missing: Vec<String>,
    shots: Option<PathBuf>,
}

fn parse_args() -> Args {
    let mut a = Args {
        w: 1072,
        h: 1448,
        scale: 0.6,
        lang: Lang::En,
        root: None,
        catalog: None,
        keys: Vec::new(),
        model: "PocketBook Verse Pro Color".into(),
        firmware: "U743.6.8.2056".into(),
        glibc: "2.23".into(),
        missing: Vec::new(),
        shots: None,
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--size" => {
                if let Some((w, h)) = it.next().and_then(|v| {
                    let (w, h) = v.split_once('x')?;
                    Some((w.parse().ok()?, h.parse().ok()?))
                }) {
                    a.w = w;
                    a.h = h;
                }
            }
            "--scale" => a.scale = it.next().and_then(|v| v.parse().ok()).unwrap_or(a.scale),
            "--lang" => a.lang = it.next().and_then(|v| Lang::from_code(&v)).unwrap_or(a.lang),
            "--root" => a.root = it.next().map(PathBuf::from),
            "--catalog" => a.catalog = it.next(),
            "--trust-key" => a.keys.extend(it.next()),
            "--model" => a.model = it.next().unwrap_or_default(),
            "--firmware" => a.firmware = it.next().unwrap_or_default(),
            "--glibc" => a.glibc = it.next().unwrap_or_default(),
            "--missing" => a.missing.extend(it.next()),
            "--shots" => a.shots = it.next().map(PathBuf::from),
            "-h" | "--help" => {
                println!(
                    "bgstore [--size WxH] [--scale F] [--lang en|bg] [--root DIR] [--catalog URL|FILE]\n\
                     \x20       [--trust-key HEX] [--model NAME] [--firmware VER] [--glibc VER] [--missing FUNCTION]...\n\
                     bgstore --shots DIR   (walk through the screens without a window and save PNGs)"
                );
                std::process::exit(0);
            }
            other => eprintln!("unknown argument: {other}"),
        }
    }
    a
}

/// The simulated reader storage lives in %LOCALAPPDATA%\bgstore\ext1 unless --root is given.
fn default_root() -> PathBuf {
    match std::env::var_os("LOCALAPPDATA").or_else(|| std::env::var_os("HOME")) {
        Some(d) => PathBuf::from(d).join("bgstore").join("ext1"),
        None => std::env::current_dir().unwrap_or_default().join("bgstore-ext1"),
    }
}

pub fn run() {
    let args = parse_args();
    let root = args.root.clone().unwrap_or_else(default_root);
    let layout = Layout::new(&root);
    let catalog_url = args.catalog.clone().unwrap_or_else(|| crate::app::catalog_url(&layout, bgstore_core::default_catalog_url()));
    let mut keys: Vec<String> = bgstore_core::TRUSTED_KEYS.iter().map(|s| s.to_string()).collect();
    keys.extend(args.keys.iter().cloned());
    let missing = args.missing.clone();
    let device = Device {
        model: args.model.clone(),
        firmware: Version::from_firmware(&args.firmware),
        firmware_text: args.firmware.clone(),
        glibc: Version::parse(&args.glibc),
        color: Device::color_from_model(&args.model),
        touch: Some(true),
        screen: (args.w, args.h),
    };
    println!("simulated reader storage: {}\napp list: {catalog_url}", root.display());
    let cfg = Config {
        w: args.w,
        h: args.h,
        layout,
        catalog_url,
        trusted_keys: keys,
        device,
        // A PC has no libinkview.so: functions named with --missing count as absent.
        has_symbol: Box::new(move |s| Some(!missing.iter().any(|m| m == s))),
        system_lang: args.lang,
    };
    let mut app = App::new(cfg);

    if let Some(dir) = &args.shots {
        screenshots(&mut app, dir);
        return;
    }

    let (w, h) = (args.w, args.h);
    let ww = (w as f32 * args.scale) as usize;
    let wh = (h as f32 * args.scale) as usize;
    let opts = WindowOptions { resize: true, scale_mode: ScaleMode::Stretch, ..WindowOptions::default() };
    let mut win = Window::new("BG Store — PocketBook simulator", ww, wh, opts).expect("cannot open window");
    win.set_target_fps(60);

    let mut buf = vec![0u32; (w * h) as usize];
    let mut tracker = Tracker::new(w);
    let mut was_down = false;
    let mut last_wheel = Instant::now();
    let mut pending: Vec<Input> = Vec::new();

    let first = app.start();
    present(&mut win, &app, first.refresh, &mut buf);
    if first.connect {
        pending.push(Input::Connected); // a PC is normally online already
    }

    while win.is_open() {
        let mut inputs = std::mem::take(&mut pending);
        let (cw, ch) = win.get_size();
        if let Some((mx, my)) = win.get_mouse_pos(MouseMode::Clamp) {
            let x = (mx * w as f32 / cw.max(1) as f32) as i32;
            let y = (my * h as f32 / ch.max(1) as f32) as i32;
            let down = win.get_mouse_down(MouseButton::Left);
            if down && !was_down {
                tracker.down(x, y);
            } else if down {
                tracker.moved(x, y);
            } else if was_down {
                if let Some(g) = tracker.up(x, y) {
                    inputs.push(Input::Gesture(g));
                }
            }
            was_down = down;
        }
        if let Some((_, dy)) = win.get_scroll_wheel() {
            if dy.abs() > 0.5 && last_wheel.elapsed() > Duration::from_millis(250) {
                last_wheel = Instant::now();
                inputs.push(Input::Key(if dy < 0.0 { Key::Next } else { Key::Prev }));
            }
        }
        for k in win.get_keys_pressed(KeyRepeat::Yes) {
            use minifb::Key as K;
            let key = match k {
                K::Right | K::PageDown | K::Down => Some(Key::Next),
                K::Left | K::PageUp | K::Up => Some(Key::Prev),
                K::Escape | K::Backspace => Some(Key::Back),
                _ => None,
            };
            inputs.extend(key.map(Input::Key));
        }

        let mut refresh = Refresh::None;
        let mut quit = false;
        for i in inputs {
            let o = app.handle(i);
            refresh = refresh.merge(o.refresh);
            quit |= o.quit;
            if o.connect {
                pending.push(Input::Connected);
            }
        }
        if quit {
            break;
        }
        if app.has_idle_work() && !tracker.is_down() {
            refresh = refresh.merge(app.idle().refresh);
        }
        if refresh != Refresh::None {
            present(&mut win, &app, refresh, &mut buf);
        } else {
            win.update();
        }
    }
    app.shutdown();
}

fn present(win: &mut Window, app: &App, refresh: Refresh, buf: &mut [u32]) {
    let f = app.frame();
    let (w, h) = (f.w as usize, f.h as usize);
    if refresh == Refresh::Full {
        // imitate the e-ink "flash"
        buf.fill(0);
        let _ = win.update_with_buffer(buf, w, h);
        std::thread::sleep(Duration::from_millis(70));
    }
    for (d, s) in buf.iter_mut().zip(f.buf.chunks_exact(3)) {
        *d = (s[0] as u32) << 16 | (s[1] as u32) << 8 | s[2] as u32;
    }
    let _ = win.update_with_buffer(buf, w, h);
}

/// Smoke test: drive the app without a window and save each screen as a PNG.
/// Walks: app list → install the first app → list → remove it → "This reader" → other language.
fn screenshots(app: &mut App, dir: &Path) {
    let _ = std::fs::create_dir_all(dir);
    let save = |app: &App, name: &str| {
        let f = app.frame();
        let path = dir.join(name);
        let _ = image::save_buffer(&path, &f.buf, f.w as u32, f.h as u32, image::ExtendedColorType::Rgb8);
        println!("{}", path.display());
    };
    let settle = |app: &mut App| {
        let t0 = Instant::now();
        while app.has_idle_work() && t0.elapsed() < Duration::from_secs(120) {
            app.idle();
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    let tap = |app: &mut App, name: &str| -> bool {
        match app.find_hit(name) {
            Some((x, y)) => {
                app.handle(Input::Gesture(Gesture::Tap(x, y)));
                true
            }
            None => {
                println!("(no \"{name}\" on this screen)");
                false
            }
        }
    };

    app.start();
    app.handle(Input::Connected);
    settle(app);
    save(app, "1-apps.png");

    if tap(app, "Action(0)") {
        save(app, "2-installing.png");
        settle(app);
        save(app, "3-installed.png");
    }
    tap(app, "Back");
    save(app, "4-apps-after-install.png");

    if tap(app, "Row(0)") && tap(app, "Remove") {
        save(app, "5-remove-confirm.png");
        tap(app, "RemoveKeep");
        save(app, "6-removed.png");
    }
    tap(app, "Device");
    save(app, "7-device.png");
    tap(app, "Lang");
    tap(app, "Apps");
    save(app, "8-apps-other-language.png");
    tap(app, "Lang");
    app.shutdown();
}
