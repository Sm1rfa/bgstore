//! PocketBook backend: talks to the firmware's libinkview.so, loaded at runtime with dlopen,
//! so no PocketBook SDK is needed to build.
//!
//! Installed as /mnt/ext1/applications/bgstore.app (a small launcher script) plus
//! /mnt/ext1/applications/bgstore/bgstore (this program); see launcher/bgstore.app.
//!
//! Besides drawing and touch input it uses:
//! - `QueryNetwork` / `NetConnect` to bring Wi-Fi up (the firmware shows its own dialogs),
//! - `GetDeviceModel`, `GetSoftwareVersion`, `QueryTouchpanel` to describe the reader,
//! - dlsym on libinkview.so to check which functions an app needs that the firmware lacks.
//!
//! Function signatures and constants are those of `inkview.h` in PocketBook's public SDK
//! (github.com/pocketbook/SDK_6.3.0, branches 5.19 and 6.5).

#![allow(non_upper_case_globals)]

use crate::app::{App, Config, Input, Key, Output, Refresh};
use crate::gesture::Tracker;
use crate::i18n::Lang;
use bgstore_core::compat::Device;
use bgstore_core::install::Layout;
use bgstore_core::version::Version;
use libloading::Library;
use std::cell::RefCell;
use std::ffi::{c_char, c_int, CStr};
use std::io::Write;
use std::sync::OnceLock;

const EVT_INIT: c_int = 21;
const EVT_EXIT: c_int = 22;
const EVT_SHOW: c_int = 23;
const EVT_KEYPRESS: c_int = 25;
const EVT_KEYREPEAT: c_int = 28;
const EVT_POINTERUP: c_int = 29;
const EVT_POINTERDOWN: c_int = 30;
const EVT_POINTERMOVE: c_int = 31;
const EVT_REPAINT: c_int = 43;
const EVT_FOREGROUND: c_int = 151;

const IV_KEY_UP: c_int = 0x11;
const IV_KEY_DOWN: c_int = 0x12;
const IV_KEY_LEFT: c_int = 0x13;
const IV_KEY_RIGHT: c_int = 0x14;
const IV_KEY_MINUS: c_int = 0x15;
const IV_KEY_PLUS: c_int = 0x16;
const IV_KEY_PREV: c_int = 0x18;
const IV_KEY_NEXT: c_int = 0x19;
const IV_KEY_HOME: c_int = 0x1a;
const IV_KEY_BACK: c_int = 0x1b;
const IV_KEY_PREV2: c_int = 0x1c;
const IV_KEY_NEXT2: c_int = 0x1d;

const IMAGE_RGB: c_int = 24;
const PANEL_DISABLED: c_int = 0;
/// QueryNetwork() bits: any "ready" bit means a connection is up.
const NET_CONNECTED: c_int = 0x0f00;
const NET_OK: c_int = 0;

/// The reader's internal storage.
const ROOT: &str = "/mnt/ext1";
/// The store's settings, records and log.
const DATA_DIR: &str = "/mnt/ext1/system/config/bgstore";

type Handler = extern "C" fn(c_int, c_int, c_int) -> c_int;
type TimerProc = extern "C" fn();

struct Ink {
    lib: Library,
    main: unsafe extern "C" fn(Handler),
    close_app: unsafe extern "C" fn(),
    screen_w: unsafe extern "C" fn() -> c_int,
    screen_h: unsafe extern "C" fn() -> c_int,
    full_update: unsafe extern "C" fn(),
    partial_update: unsafe extern "C" fn(c_int, c_int, c_int, c_int),
    stretch: unsafe extern "C" fn(*const u8, c_int, c_int, c_int, c_int, c_int, c_int, c_int, c_int, c_int),
    set_weak_timer: unsafe extern "C" fn(*const c_char, TimerProc, c_int),
    set_orientation: Option<unsafe extern "C" fn(c_int)>,
    set_panel_type: Option<unsafe extern "C" fn(c_int)>,
    current_lang: Option<unsafe extern "C" fn() -> *const c_char>,
    query_network: Option<unsafe extern "C" fn() -> c_int>,
    net_connect: Option<unsafe extern "C" fn(*const c_char) -> c_int>,
    net_error: Option<unsafe extern "C" fn(c_int) -> *const c_char>,
    // char *GetDeviceModel();  char *GetSoftwareVersion();  int QueryTouchpanel();
    device_model: Option<unsafe extern "C" fn() -> *const c_char>,
    software_version: Option<unsafe extern "C" fn() -> *const c_char>,
    query_touchpanel: Option<unsafe extern "C" fn() -> c_int>,
}

static INK: OnceLock<Ink> = OnceLock::new();

extern "C" {
    // glibc: the version of the C library the firmware runs
    fn gnu_get_libc_version() -> *const c_char;
}

struct State {
    app: App,
    tracker: Tracker,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn log(msg: &str) {
    let _ = std::fs::create_dir_all(DATA_DIR);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(format!("{DATA_DIR}/log.txt")) {
        let _ = writeln!(f, "{msg}");
    }
}

fn load() -> Result<Ink, String> {
    unsafe {
        let lib = Library::new("libinkview.so")
            .or_else(|_| Library::new("/ebrmain/lib/libinkview.so"))
            .map_err(|e| format!("cannot load libinkview.so: {e}"))?;
        macro_rules! req {
            ($name:literal) => {
                *lib.get($name).map_err(|e| format!("{}: {e}", String::from_utf8_lossy($name)))?
            };
        }
        macro_rules! opt {
            ($name:literal) => {
                lib.get($name).ok().map(|s| *s)
            };
        }
        Ok(Ink {
            main: req!(b"InkViewMain\0"),
            close_app: req!(b"CloseApp\0"),
            screen_w: req!(b"ScreenWidth\0"),
            screen_h: req!(b"ScreenHeight\0"),
            full_update: req!(b"FullUpdate\0"),
            partial_update: req!(b"PartialUpdate\0"),
            stretch: req!(b"Stretch\0"),
            set_weak_timer: req!(b"SetWeakTimer\0"),
            set_orientation: opt!(b"SetOrientation\0"),
            set_panel_type: opt!(b"SetPanelType\0"),
            current_lang: opt!(b"currentLang\0"),
            query_network: opt!(b"QueryNetwork\0"),
            net_connect: opt!(b"NetConnect\0"),
            net_error: opt!(b"NetError\0"),
            device_model: opt!(b"GetDeviceModel\0"),
            software_version: opt!(b"GetSoftwareVersion\0"),
            query_touchpanel: opt!(b"QueryTouchpanel\0"),
            lib,
        })
    }
}

fn ink() -> &'static Ink {
    INK.get().expect("inkview not loaded")
}

fn c_text(p: *const c_char) -> String {
    if p.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(p) }.to_string_lossy().trim().to_string()
    }
}

/// Does libinkview.so export `name`? Checked with dlsym, so it reflects this firmware exactly.
fn has_symbol(name: &str) -> Option<bool> {
    let mut n = name.as_bytes().to_vec();
    n.push(0);
    Some(unsafe { ink().lib.get::<*const ()>(&n) }.is_ok())
}

pub fn run() {
    std::panic::set_hook(Box::new(|info| log(&format!("panic: {info}"))));
    match load() {
        Ok(i) => {
            let _ = INK.set(i);
        }
        Err(e) => {
            log(&e);
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
    unsafe { (ink().main)(handler) };
}

extern "C" fn handler(t: c_int, p1: c_int, p2: c_int) -> c_int {
    std::panic::catch_unwind(|| handle_event(t, p1, p2)).unwrap_or(0)
}

fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|s| s.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

fn handle_event(t: c_int, p1: c_int, p2: c_int) -> c_int {
    match t {
        EVT_INIT => {
            init();
            1
        }
        EVT_SHOW | EVT_REPAINT | EVT_FOREGROUND => {
            with_state(|s| present(&s.app, Refresh::Full));
            1
        }
        EVT_POINTERDOWN => {
            with_state(|s| s.tracker.down(p1, p2));
            1
        }
        EVT_POINTERMOVE => {
            with_state(|s| s.tracker.moved(p1, p2));
            1
        }
        EVT_POINTERUP => {
            if let Some(Some(g)) = with_state(|s| s.tracker.up(p1, p2)) {
                dispatch(Input::Gesture(g));
            }
            1
        }
        EVT_KEYPRESS | EVT_KEYREPEAT => match map_key(p1) {
            Some(k) => {
                dispatch(Input::Key(k));
                1
            }
            None => 0,
        },
        EVT_EXIT => {
            with_state(|s| s.app.shutdown());
            1
        }
        _ => 0,
    }
}

fn map_key(k: c_int) -> Option<Key> {
    Some(match k {
        IV_KEY_NEXT | IV_KEY_NEXT2 | IV_KEY_RIGHT | IV_KEY_DOWN | IV_KEY_PLUS => Key::Next,
        IV_KEY_PREV | IV_KEY_PREV2 | IV_KEY_LEFT | IV_KEY_UP | IV_KEY_MINUS => Key::Prev,
        IV_KEY_BACK => Key::Back,
        IV_KEY_HOME => Key::Home,
        _ => return None,
    })
}

fn device(w: i32, h: i32) -> Device {
    let ink = ink();
    let model = ink.device_model.map(|f| c_text(unsafe { f() })).unwrap_or_default();
    let firmware_text = ink.software_version.map(|f| c_text(unsafe { f() })).unwrap_or_default();
    let glibc = Version::parse(&c_text(unsafe { gnu_get_libc_version() }));
    Device {
        firmware: Version::from_firmware(&firmware_text),
        color: Device::color_from_model(&model),
        touch: ink.query_touchpanel.map(|f| unsafe { f() } != 0),
        glibc,
        model,
        firmware_text,
        screen: (w, h),
    }
}

fn init() {
    let ink = ink();
    unsafe {
        if let Some(f) = ink.set_panel_type {
            f(PANEL_DISABLED); // no status bar: the app draws the whole screen
        }
        if let Some(f) = ink.set_orientation {
            f(0);
        }
    }
    let (w, h) = unsafe { ((ink.screen_w)(), (ink.screen_h)()) };
    let dev = device(w, h);
    let lang = system_lang(ink);
    log(&format!(
        "start {}: screen {w}x{h}, model {:?}, firmware {:?}, glibc {:?}, touch {:?}, language {lang:?}",
        env!("CARGO_PKG_VERSION"),
        dev.model,
        dev.firmware_text,
        dev.glibc.as_ref().map(|v| v.to_string()),
        dev.touch
    ));
    let layout = Layout::new(ROOT);
    let cfg = Config {
        w,
        h,
        catalog_url: crate::app::catalog_url(&layout, bgstore_core::default_catalog_url()),
        layout,
        trusted_keys: bgstore_core::TRUSTED_KEYS.iter().map(|s| s.to_string()).collect(),
        device: dev,
        has_symbol: Box::new(has_symbol),
        system_lang: lang,
    };
    let mut app = App::new(cfg);
    let out = app.start();
    present(&app, out.refresh);
    STATE.with(|s| *s.borrow_mut() = Some(State { app, tracker: Tracker::new(w) }));
    follow_up(out);
}

/// The reader's interface language: ask InkView, else read the global config file.
fn system_lang(ink: &Ink) -> Lang {
    if let Some(f) = ink.current_lang {
        if let Some(l) = Lang::from_code(&c_text(unsafe { f() })) {
            return l;
        }
    }
    for cfg in ["/mnt/ext1/system/config/global.cfg", "/ebrmain/config/global.cfg"] {
        if let Ok(text) = std::fs::read_to_string(cfg) {
            for line in text.lines() {
                if let Some(l) = line.trim().strip_prefix("language=").and_then(Lang::from_code) {
                    return l;
                }
            }
        }
    }
    Lang::En
}

fn dispatch(input: Input) {
    let out = with_state(|s| {
        let o = s.app.handle(input);
        present(&s.app, o.refresh);
        o
    });
    if let Some(o) = out {
        follow_up(o);
    }
}

/// Act on an app output outside the state borrow (these calls may re-enter the handler).
fn follow_up(o: Output) {
    let ink = ink();
    if o.quit {
        unsafe { (ink.close_app)() };
        return;
    }
    if o.connect {
        // Run from a timer so the "Connecting…" screen is shown first.
        unsafe { (ink.set_weak_timer)(c"bgstore_connect".as_ptr(), connect_tick, 50) };
    }
    schedule_idle();
}

extern "C" fn connect_tick() {
    let _ = std::panic::catch_unwind(|| {
        let ink = ink();
        let up = ink.query_network.map(|q| unsafe { q() } & NET_CONNECTED != 0).unwrap_or(false);
        if !up {
            if let Some(f) = ink.net_connect {
                let r = unsafe { f(std::ptr::null()) };
                if r != NET_OK {
                    let msg = ink.net_error.map(|e| c_text(unsafe { e(r) })).unwrap_or_default();
                    log(&format!("NetConnect failed: {r} {msg}"));
                }
            }
        }
        dispatch(Input::Connected);
    });
}

extern "C" fn idle_tick() {
    let _ = std::panic::catch_unwind(|| {
        let more = with_state(|s| {
            if !s.tracker.is_down() && s.app.has_idle_work() {
                let o = s.app.idle();
                present(&s.app, o.refresh);
            }
            s.app.has_idle_work()
        });
        if more == Some(true) {
            unsafe { (ink().set_weak_timer)(c"bgstore_idle".as_ptr(), idle_tick, 100) };
        }
    });
}

fn schedule_idle() {
    if with_state(|s| s.app.has_idle_work()) == Some(true) {
        unsafe { (ink().set_weak_timer)(c"bgstore_idle".as_ptr(), idle_tick, 100) };
    }
}

fn present(app: &App, refresh: Refresh) {
    if refresh == Refresh::None {
        return;
    }
    let ink = ink();
    let f = app.frame();
    unsafe {
        (ink.stretch)(f.buf.as_ptr(), IMAGE_RGB, f.w, f.h, f.w * 3, 0, 0, f.w, f.h, 0);
        match refresh {
            Refresh::Full => (ink.full_update)(),
            Refresh::Partial(r) => {
                let r = r.intersect(&f.rect());
                (ink.partial_update)(r.x, r.y, r.w, r.h)
            }
            Refresh::None => {}
        }
    }
}
