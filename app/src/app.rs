//! The platform-independent store app: screens, layout and input handling.
//!
//! Platforms feed `Input`s in and get back an `Output` that says how to refresh the screen
//! from `App::frame()` and whether to do something only the platform can (connect to Wi-Fi,
//! quit). Network work runs in `jobs`; the platform calls `App::idle()` while
//! `App::has_idle_work()` is true.
//!
//! Screens: the app list, an app's details (install / update / remove), and "This reader"
//! (what the store found out about the device). Laid out for 1072×1448, scaled for other sizes.

use crate::geom::Rect;
use crate::gesture::{Dir, Gesture};
use crate::i18n::{Lang, Tr};
use crate::jobs::{Event, Jobs};
use crate::render::{Frame, Rgb, Text, BLACK, GREY, LIGHT, WHITE};
use bgstore_core::compat::{self, Compat, Device, Level};
use bgstore_core::install::{self, Installed, Layout, Records};
use bgstore_core::manifest::Manifest;
use bgstore_core::version::Version;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Next,
    Prev,
    Back,
    /// The device's Home key (quits).
    #[cfg_attr(not(target_arch = "arm"), allow(dead_code))]
    Home,
}

#[derive(Clone, Debug)]
pub enum Input {
    Gesture(Gesture),
    Key(Key),
    /// The platform finished trying to connect to the network (successfully or not).
    Connected,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Refresh {
    #[default]
    None,
    /// Fast, non-flashing update of a region.
    Partial(Rect),
    /// Full flashing refresh (clears e-ink ghosting).
    Full,
}

impl Refresh {
    #[cfg_attr(target_arch = "arm", allow(dead_code))]
    pub fn merge(self, o: Refresh) -> Refresh {
        match (self, o) {
            (Refresh::Full, _) | (_, Refresh::Full) => Refresh::Full,
            (Refresh::None, x) | (x, Refresh::None) => x,
            (Refresh::Partial(a), Refresh::Partial(b)) => Refresh::Partial(a.union(&b)),
        }
    }
}

#[derive(Default)]
pub struct Output {
    pub refresh: Refresh,
    pub quit: bool,
    /// Make sure the network is up, then send `Input::Connected`.
    pub connect: bool,
}

/// Everything the platform knows and the app needs.
pub struct Config {
    pub w: i32,
    pub h: i32,
    pub layout: Layout,
    pub catalog_url: String,
    pub trusted_keys: Vec<String>,
    pub device: Device,
    /// Does libinkview.so export this function? (None = cannot tell, e.g. on a PC.)
    pub has_symbol: Box<dyn Fn(&str) -> Option<bool>>,
    /// The interface language of the reader.
    pub system_lang: Lang,
}

#[derive(Clone, Debug, PartialEq)]
enum Hit {
    Apps,
    Device,
    Refresh,
    Lang,
    Exit,
    Back,
    Row(usize),
    Action(usize),
    Remove,
    RemoveKeep,
    RemoveAll,
    Cancel,
    PrevPage,
    NextPage,
    Nothing,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Screen {
    List,
    Detail(usize),
    Device,
}

enum Load {
    /// Waiting for the network.
    Idle,
    Loading,
    Ready,
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Install,
    Update,
    Reinstall,
}

struct Item {
    id: String,
    manifest: Option<Manifest>,
    error: Option<String>,
    installed: Installed,
    compat: Option<Compat>,
}

/// Drawing state: the frame, fonts and the tap targets of the current screen.
struct Ui {
    frame: Frame,
    text: Text,
    hits: Vec<(Rect, Hit)>,
}

impl Ui {
    fn u(&self, v: i32) -> i32 {
        v * self.frame.w / 1072
    }
    fn px(&self, v: f32) -> f32 {
        v * self.frame.w as f32 / 1072.0
    }
    fn hit(&mut self, r: Rect, h: Hit) {
        self.hits.push((r, h));
    }
    fn draw(&mut self, s: &str, x: i32, baseline: i32, px: f32, bold: bool, c: Rgb) -> i32 {
        let px = self.px(px);
        self.text.draw(&mut self.frame, s, x, baseline, px, bold, c)
    }
    fn fit(&self, s: &str, px: f32, bold: bool, w: i32) -> String {
        self.text.ellipsize(s, self.px(px), bold, w)
    }
    /// Word-wrap, keeping the text's own line breaks.
    fn wrap(&self, s: &str, px: f32, bold: bool, w: i32, max_lines: usize) -> Vec<String> {
        let mut out = Vec::new();
        for para in s.lines() {
            if out.len() >= max_lines {
                break;
            }
            if para.trim().is_empty() {
                out.push(String::new());
                continue;
            }
            out.extend(self.text.wrap(para, self.px(px), bold, w, max_lines - out.len()));
        }
        out
    }
    fn button(&mut self, r: Rect, label: &str, hit: Hit, filled: bool) {
        let t = self.u(3).max(2);
        if filled {
            self.frame.fill(r, BLACK);
        } else {
            self.frame.fill(r, WHITE);
            self.frame.outline(r, t, BLACK);
        }
        let px = self.px(34.0);
        self.text.draw_centered(&mut self.frame, label, r, px, true, if filled { WHITE } else { BLACK });
        self.hit(r, hit);
    }
    fn line(&mut self, y: i32) {
        let r = Rect::new(0, y, self.frame.w, self.u(2).max(1));
        self.frame.fill(r, BLACK);
    }
}

pub struct App {
    ui: Ui,
    cfg: Config,
    lang: Lang,
    /// "auto" follows the reader; "en" / "bg" were picked with the language button.
    lang_setting: String,
    jobs: Jobs,
    load: Load,
    gen: u64,
    items: Vec<Item>,
    screen: Screen,
    page: usize,
    pages: usize,
    confirm_remove: bool,
    /// Install running: (item index, bytes done, bytes total).
    busy: Option<(usize, u64, u64)>,
    /// Message on the details screen: (item index, text, is error).
    notice: Option<(usize, String, bool)>,
    restart_needed: bool,
    screens_shown: u32,
}

impl App {
    pub fn new(cfg: Config) -> App {
        let lang_setting = read_setting(&cfg.layout, "lang").unwrap_or_else(|| "auto".into());
        let lang = Lang::from_code(&lang_setting).unwrap_or(cfg.system_lang);
        App {
            ui: Ui { frame: Frame::new(cfg.w, cfg.h), text: Text::new(), hits: Vec::new() },
            cfg,
            lang,
            lang_setting,
            jobs: Jobs::new(),
            load: Load::Idle,
            gen: 0,
            items: Vec::new(),
            screen: Screen::List,
            page: 0,
            pages: 1,
            confirm_remove: false,
            busy: None,
            notice: None,
            restart_needed: false,
            screens_shown: 0,
        }
    }

    pub fn frame(&self) -> &Frame {
        &self.ui.frame
    }

    pub fn tr(&self) -> &'static Tr {
        Tr::get(self.lang)
    }

    pub fn start(&mut self) -> Output {
        self.redraw();
        Output { refresh: Refresh::Full, connect: true, ..Default::default() }
    }

    pub fn has_idle_work(&self) -> bool {
        self.jobs.busy()
    }

    pub fn shutdown(&mut self) {}

    /// For the simulator's smoke test: the centre of the first tap target whose name starts
    /// with `name` (e.g. "Action(0)", "Remove", "Device").
    #[cfg_attr(target_arch = "arm", allow(dead_code))]
    pub fn find_hit(&self, name: &str) -> Option<(i32, i32)> {
        self.ui
            .hits
            .iter()
            .find(|(_, h)| format!("{h:?}").starts_with(name))
            .map(|(r, _)| (r.x + r.w / 2, r.y + r.h / 2))
    }

    pub fn idle(&mut self) -> Output {
        let events = self.jobs.poll();
        if events.is_empty() {
            return Output::default();
        }
        for e in events {
            self.on_event(e);
        }
        self.redraw();
        self.partial()
    }

    fn on_event(&mut self, e: Event) {
        match e {
            Event::Catalog { gen, result } if gen == self.gen => match result {
                Ok(ids) => {
                    self.items = ids
                        .into_iter()
                        .map(|id| Item { id, manifest: None, error: None, installed: Installed::No, compat: None })
                        .collect();
                    self.load = Load::Ready;
                }
                Err(e) => self.load = Load::Failed(e),
            },
            Event::Manifest { gen, id, result } if gen == self.gen => {
                let records = Records::load(&self.cfg.layout);
                if let Some(it) = self.items.iter_mut().find(|i| i.id == id) {
                    match result {
                        Ok(m) => {
                            it.compat = Some(compat::check(&m.requires, &self.cfg.device, &*self.cfg.has_symbol));
                            it.installed = install::installed_state(&self.cfg.layout, &records, &m);
                            it.manifest = Some(*m);
                        }
                        Err(e) => it.error = Some(e),
                    }
                }
            }
            Event::Progress { id, done, total } => {
                if let Some((i, d, t)) = &mut self.busy {
                    if self.items.get(*i).is_some_and(|it| it.id == id) {
                        *d = done;
                        *t = total;
                    }
                }
            }
            Event::Installed { id, result } => {
                self.busy = None;
                let idx = self.items.iter().position(|i| i.id == id).unwrap_or(0);
                match result {
                    Ok(restart) => {
                        self.restart_needed |= restart;
                        let msg = if restart { self.tr().restart_needed } else { self.tr().done_installed };
                        self.notice = Some((idx, msg.into(), false));
                    }
                    Err(e) => self.notice = Some((idx, format!("{} {e}", self.tr().failed), true)),
                }
                self.refresh_installed();
            }
            _ => {} // answers of an earlier load
        }
    }

    fn refresh_installed(&mut self) {
        let records = Records::load(&self.cfg.layout);
        for it in &mut self.items {
            if let Some(m) = &it.manifest {
                it.installed = install::installed_state(&self.cfg.layout, &records, m);
            }
        }
    }

    fn start_load(&mut self) {
        self.gen += 1;
        self.load = Load::Loading;
        self.items.clear();
        self.page = 0;
        self.jobs.load(self.gen, self.cfg.catalog_url.clone(), self.cfg.trusted_keys.clone());
    }

    pub fn handle(&mut self, input: Input) -> Output {
        match input {
            Input::Connected => {
                self.start_load();
                self.redraw();
                self.partial()
            }
            Input::Key(Key::Home) => Output { quit: true, ..Default::default() },
            Input::Key(Key::Back) => self.back(),
            Input::Key(Key::Next) | Input::Gesture(Gesture::Swipe(Dir::Left)) => self.turn(1),
            Input::Key(Key::Prev) | Input::Gesture(Gesture::Swipe(Dir::Right)) => self.turn(-1),
            Input::Gesture(Gesture::Tap(x, y)) | Input::Gesture(Gesture::LongPress(x, y)) => {
                let hit = self.ui.hits.iter().rev().find(|(r, _)| r.contains(x, y)).map(|(_, h)| h.clone());
                match hit {
                    Some(h) => self.on_hit(h),
                    None => Output::default(),
                }
            }
            Input::Gesture(Gesture::Swipe(_)) => Output::default(),
        }
    }

    fn back(&mut self) -> Output {
        if self.confirm_remove {
            self.confirm_remove = false;
            self.redraw();
            return self.partial();
        }
        match self.screen {
            Screen::List => Output::default(),
            _ => self.show(Screen::List),
        }
    }

    fn turn(&mut self, d: i32) -> Output {
        if self.screen != Screen::List {
            return Output::default();
        }
        let p = (self.page as i32 + d).clamp(0, self.pages.saturating_sub(1) as i32) as usize;
        if p == self.page {
            return Output::default();
        }
        self.page = p;
        self.redraw();
        self.partial()
    }

    fn on_hit(&mut self, h: Hit) -> Output {
        match h {
            Hit::Apps => self.show(Screen::List),
            Hit::Device => self.show(Screen::Device),
            Hit::Refresh => {
                self.notice = None;
                self.screen = Screen::List;
                // the network may have dropped meanwhile: ask the platform first
                self.load = Load::Idle;
                self.redraw();
                Output { refresh: Refresh::Full, connect: true, ..Default::default() }
            }
            Hit::Lang => {
                self.lang = if self.lang == Lang::En { Lang::Bg } else { Lang::En };
                self.lang_setting = self.lang.code().into();
                write_setting(&self.cfg.layout, "lang", &self.lang_setting);
                self.redraw();
                Output { refresh: Refresh::Full, ..Default::default() }
            }
            Hit::Exit => Output { quit: true, ..Default::default() },
            Hit::Back => self.back(),
            Hit::PrevPage => self.turn(-1),
            Hit::NextPage => self.turn(1),
            Hit::Row(i) => {
                self.notice = None;
                self.show(Screen::Detail(i))
            }
            Hit::Action(i) => {
                self.begin_install(i);
                if self.screen == Screen::List {
                    // show the progress on the details screen
                    return self.show(Screen::Detail(i));
                }
                self.redraw();
                self.partial()
            }
            Hit::Remove => {
                self.confirm_remove = true;
                self.redraw();
                self.partial()
            }
            Hit::RemoveKeep | Hit::RemoveAll => {
                if let Screen::Detail(i) = self.screen {
                    self.remove(i, h == Hit::RemoveAll);
                }
                self.confirm_remove = false;
                self.redraw();
                self.partial()
            }
            Hit::Cancel => {
                self.confirm_remove = false;
                self.redraw();
                self.partial()
            }
            Hit::Nothing => Output::default(),
        }
    }

    fn begin_install(&mut self, i: usize) {
        if self.busy.is_some() || self.restart_needed {
            return;
        }
        let Some(m) = self.items.get(i).and_then(|it| it.manifest.clone()) else { return };
        let deferred = if m.id == bgstore_core::SELF_ID { vec![bgstore_core::SELF_BINARY.to_string()] } else { vec![] };
        self.notice = None;
        self.busy = Some((i, 0, m.package.size));
        self.jobs.install(self.cfg.layout.clone(), m, deferred);
    }

    fn remove(&mut self, i: usize, settings: bool) {
        let Some(it) = self.items.get(i) else { return };
        let r = install::remove(&self.cfg.layout, &it.id, it.manifest.as_ref(), settings);
        self.notice = Some(match r {
            Ok(()) => (i, self.tr().done_removed.into(), false),
            Err(e) => (i, format!("{} {e}", self.tr().failed), true),
        });
        self.refresh_installed();
    }

    fn show(&mut self, s: Screen) -> Output {
        self.screen = s;
        self.confirm_remove = false;
        self.redraw();
        self.screens_shown += 1;
        // a full flashing refresh every few screens clears e-ink ghosting
        if self.screens_shown % 6 == 0 {
            Output { refresh: Refresh::Full, ..Default::default() }
        } else {
            self.partial()
        }
    }

    fn partial(&self) -> Output {
        Output { refresh: Refresh::Partial(self.ui.frame.rect()), ..Default::default() }
    }

    // ----- what to offer -------------------------------------------------------------------

    fn action(&self, it: &Item) -> Option<Action> {
        let m = it.manifest.as_ref()?;
        if it.compat.as_ref().is_some_and(|c| c.level == Level::No) {
            return None;
        }
        let new = Version::parse(&m.version)?;
        let newer = |v: &str| Version::parse(v).is_none_or(|v| v < new);
        Some(match &it.installed {
            Installed::No => Action::Install,
            Installed::OldApp(_) => Action::Update,
            Installed::Manual(None) => Action::Update,
            Installed::Manual(Some(v)) | Installed::Store(v) => {
                if newer(v) {
                    Action::Update
                } else {
                    Action::Reinstall
                }
            }
        })
    }

    fn action_label(&self, a: Action) -> &'static str {
        match a {
            Action::Install => self.tr().install,
            Action::Update => self.tr().update,
            Action::Reinstall => self.tr().reinstall,
        }
    }

    fn status_line(&self, it: &Item) -> String {
        let tr = self.tr();
        let Some(m) = &it.manifest else {
            return if it.error.is_some() { tr.app_failed.into() } else { tr.loading.into() };
        };
        let new = &m.version;
        let newer = |v: &str| match (Version::parse(v), Version::parse(new)) {
            (Some(a), Some(b)) => a < b,
            _ => true,
        };
        let tail = |v: &str| if newer(v) { format!("{new} {}", tr.available) } else { tr.up_to_date.into() };
        match &it.installed {
            Installed::No => format!("{} · {new} · {}", tr.not_installed, tr.size_mb(m.package.size)),
            Installed::Store(v) => format!("{} {v} · {}", tr.installed, tail(v)),
            Installed::Manual(Some(v)) => format!("{} {v} · {}", tr.installed_by_hand, tail(v)),
            Installed::Manual(None) => {
                format!("{} ({}) · {new} {}", tr.installed_by_hand, tr.unknown_version, tr.available)
            }
            Installed::OldApp(old) => format!("{} {old} · {new}", tr.replaces_old),
        }
    }

    fn compat_line(&self, it: &Item) -> (String, bool) {
        let tr = self.tr();
        let Some(c) = &it.compat else { return (String::new(), false) };
        let first = c.reasons.first().map(|r| tr.reason(r, self.lang));
        match (c.level, first) {
            (Level::Ok, _) => (tr.compatible.into(), false),
            (Level::Limited, Some(r)) => (format!("{}: {r}", tr.limited), false),
            (Level::No, Some(r)) => (format!("{}: {r}", tr.incompatible), true),
            (Level::Limited, None) => (tr.limited.into(), false),
            (Level::No, None) => (tr.incompatible.into(), true),
        }
    }

    fn name(&self, it: &Item) -> String {
        match &it.manifest {
            Some(m) => m.name.get(self.lang.code()).to_string(),
            None => it.id.clone(),
        }
    }

    // ----- drawing -------------------------------------------------------------------------

    fn redraw(&mut self) {
        let (w, h) = (self.ui.frame.w, self.ui.frame.h);
        self.ui.frame.fill(Rect::new(0, 0, w, h), WHITE);
        self.ui.hits.clear();
        let top = self.ui.u(110);
        let bottom = h - self.ui.u(116);
        let body = Rect::new(0, top, w, bottom - top);
        match self.screen {
            Screen::List => self.draw_list(body),
            Screen::Detail(i) => self.draw_detail(body, i),
            Screen::Device => self.draw_device(body),
        }
        self.draw_header();
        self.draw_toolbar(bottom);
    }

    fn draw_header(&mut self) {
        let ui = &mut self.ui;
        let tr = Tr::get(self.lang);
        let (m, w) = (ui.u(32), ui.frame.w);
        ui.frame.fill(Rect::new(0, 0, w, ui.u(108)), WHITE);
        let title = match self.screen {
            Screen::List => tr.title.to_string(),
            Screen::Detail(_) => String::new(),
            Screen::Device => tr.device.to_string(),
        };
        let mut x = m;
        if self.screen != Screen::List {
            let r = Rect::new(0, 0, ui.u(220), ui.u(108));
            ui.draw(tr.back, m, ui.u(70), 38.0, true, BLACK);
            ui.hit(r, Hit::Back);
            x = ui.u(250);
        }
        let t = ui.fit(&title, 46.0, true, w - x - m);
        ui.draw(&t, x, ui.u(72), 46.0, true, BLACK);
        if self.screen == Screen::List && self.pages > 1 {
            let p = tr.page_of(self.page + 1, self.pages);
            let pw = ui.text.width(&p, ui.px(30.0), false);
            ui.draw(&p, w - m - pw, ui.u(70), 30.0, false, GREY);
        }
        ui.line(ui.u(108));
    }

    fn draw_toolbar(&mut self, y: i32) {
        let tr = self.tr();
        let ui = &mut self.ui;
        let (w, h) = (ui.frame.w, ui.frame.h);
        ui.frame.fill(Rect::new(0, y, w, h - y), WHITE);
        ui.line(y);
        let items: [(&str, Hit, f32); 5] = [
            (tr.apps, Hit::Apps, 5.0),
            (tr.device, Hit::Device, 5.0),
            (tr.refresh, Hit::Refresh, 4.0),
            (tr.lang_button, Hit::Lang, 2.0),
            (tr.exit, Hit::Exit, 3.0),
        ];
        let total: f32 = items.iter().map(|i| i.2).sum();
        let (gap, bh) = (ui.u(10), ui.u(84));
        let avail = (w - gap * (items.len() as i32 + 1)) as f32;
        let mut x = gap;
        for (label, hit, weight) in items {
            let bw = (avail * weight / total) as i32;
            let r = Rect::new(x, y + (h - y - bh) / 2, bw, bh);
            let active = matches!(
                (&hit, self.screen),
                (Hit::Apps, Screen::List) | (Hit::Apps, Screen::Detail(_)) | (Hit::Device, Screen::Device)
            );
            ui.button(r, label, hit, active);
            x += bw + gap;
        }
    }

    /// A centred message (and optionally a button) in the middle of the body.
    fn draw_message(&mut self, body: Rect, msg: &str, detail: Option<&str>, button: Option<(&str, Hit)>) {
        let ui = &mut self.ui;
        let cy = body.y + body.h / 3;
        let r = Rect::new(body.x, cy, body.w, ui.u(60));
        let px = ui.px(40.0);
        ui.text.draw_centered(&mut ui.frame, msg, r, px, true, BLACK);
        let mut y = cy + ui.u(110);
        if let Some(d) = detail {
            for l in ui.wrap(d, 30.0, false, body.w - ui.u(120), 4) {
                let px = ui.px(30.0);
                let r = Rect::new(body.x, y - ui.u(30), body.w, ui.u(40));
                ui.text.draw_centered(&mut ui.frame, &l, r, px, false, GREY);
                y += ui.u(42);
            }
        }
        if let Some((label, hit)) = button {
            let bw = ui.u(360);
            ui.button(Rect::new(body.x + (body.w - bw) / 2, y + ui.u(30), bw, ui.u(90)), label, hit, false);
        }
    }

    fn draw_list(&mut self, body: Rect) {
        let tr = self.tr();
        match &self.load {
            Load::Idle => return self.draw_message(body, tr.connecting, None, None),
            Load::Loading => return self.draw_message(body, tr.loading, None, None),
            Load::Failed(e) => {
                let e = e.clone();
                return self.draw_message(body, tr.load_failed, Some(&e), Some((tr.retry, Hit::Refresh)));
            }
            Load::Ready => {}
        }
        if self.items.is_empty() {
            return self.draw_message(body, tr.no_apps, None, None);
        }
        let row_h = self.ui.u(200);
        let pager_h = self.ui.u(96);
        let per_page = ((body.h / row_h) as usize).max(1);
        let per_page = if self.items.len() > per_page { (((body.h - pager_h) / row_h) as usize).max(1) } else { per_page };
        self.pages = self.items.len().div_ceil(per_page);
        self.page = self.page.min(self.pages - 1);
        let first = self.page * per_page;
        let last = (first + per_page).min(self.items.len());
        for (k, i) in (first..last).enumerate() {
            let r = Rect::new(0, body.y + k as i32 * row_h, body.w, row_h);
            self.draw_row(r, i);
        }
        if self.pages > 1 {
            let ui = &mut self.ui;
            let y = body.bottom() - pager_h + ui.u(8);
            let bw = ui.u(200);
            if self.page > 0 {
                ui.button(Rect::new(ui.u(32), y, bw, ui.u(80)), "‹", Hit::PrevPage, false);
            }
            if self.page + 1 < self.pages {
                ui.button(Rect::new(body.w - ui.u(32) - bw, y, bw, ui.u(80)), "›", Hit::NextPage, false);
            }
        }
    }

    fn draw_row(&mut self, r: Rect, i: usize) {
        let it = &self.items[i];
        let name = self.name(it);
        let status = self.status_line(it);
        let (compat, bad) = self.compat_line(it);
        let action = self.action(it).filter(|a| *a != Action::Reinstall);
        let busy = self.busy.filter(|b| b.0 == i);
        let label = match (busy, action) {
            (Some((_, d, t)), _) => Some(format!("{}%", if t > 0 { d * 100 / t } else { 0 })),
            (None, Some(a)) => Some(self.action_label(a).to_string()),
            _ => None,
        };
        let ui = &mut self.ui;
        let m = ui.u(32);
        ui.hit(r, Hit::Row(i));
        let bw = ui.u(250);
        let text_w = r.w - 2 * m - if label.is_some() { bw + ui.u(24) } else { 0 };
        let n = ui.fit(&name, 42.0, true, text_w);
        ui.draw(&n, m, r.y + ui.u(66), 42.0, true, BLACK);
        let s = ui.fit(&status, 30.0, false, text_w);
        ui.draw(&s, m, r.y + ui.u(116), 30.0, false, BLACK);
        let c = ui.fit(&compat, 28.0, bad, text_w);
        ui.draw(&c, m, r.y + ui.u(160), 28.0, bad, if bad { BLACK } else { GREY });
        if let Some(label) = label {
            let br = Rect::new(r.right() - m - bw, r.y + (r.h - ui.u(90)) / 2, bw, ui.u(90));
            let hit = if busy.is_some() { Hit::Nothing } else { Hit::Action(i) };
            ui.button(br, &label, hit, busy.is_none());
        }
        ui.frame.fill(Rect::new(m, r.bottom() - 1, r.w - 2 * m, ui.u(2).max(1)), LIGHT);
    }

    fn draw_detail(&mut self, body: Rect, i: usize) {
        let tr = self.tr();
        let Some(it) = self.items.get(i) else { return };
        let lang = self.lang.code();
        let name = self.name(it);
        let status = self.status_line(it);
        let action = self.action(it);
        let manifest = it.manifest.clone();
        let error = it.error.clone();
        let installed = it.installed != Installed::No && !matches!(it.installed, Installed::OldApp(_));
        let is_self = it.id == bgstore_core::SELF_ID;
        let compat = it.compat.clone();
        let busy = self.busy;
        let notice = self.notice.clone().filter(|n| n.0 == i);
        let (restart, confirm) = (self.restart_needed, self.confirm_remove);
        let reasons: Vec<String> = compat.iter().flat_map(|c| c.reasons.iter()).map(|r| tr.reason(r, self.lang)).collect();

        let ui = &mut self.ui;
        let (m, w) = (ui.u(40), body.w);
        let tw = w - 2 * m;
        let mut y = body.y + ui.u(70);
        for l in ui.wrap(&name, 50.0, true, tw, 2) {
            ui.draw(&l, m, y, 50.0, true, BLACK);
            y += ui.u(60);
        }
        let Some(mf) = manifest else {
            ui.draw(tr.app_failed, m, y + ui.u(20), 32.0, true, BLACK);
            for l in ui.wrap(&error.unwrap_or_default(), 28.0, false, tw, 6) {
                y += ui.u(40);
                ui.draw(&l, m, y + ui.u(40), 28.0, false, GREY);
            }
            return;
        };
        for l in ui.wrap(mf.summary.get(lang), 32.0, false, tw, 4) {
            ui.draw(&l, m, y, 32.0, false, BLACK);
            y += ui.u(42);
        }
        y += ui.u(14);
        let s = ui.fit(&status, 30.0, false, tw);
        ui.draw(&s, m, y, 30.0, false, GREY);
        y += ui.u(42);
        let size = format!("{}: {}{}", tr.size, tr.size_mb(mf.package.size), if mf.released.is_empty() { String::new() } else { format!(" · {}", mf.released) });
        ui.draw(&size, m, y, 30.0, false, GREY);
        y += ui.u(58);

        // compatibility
        if let Some(c) = &compat {
            let head = match c.level {
                Level::Ok => tr.compatible,
                Level::Limited => tr.limited,
                Level::No => tr.incompatible,
            };
            ui.draw(head, m, y, 34.0, true, BLACK);
            y += ui.u(44);
            for r in &reasons {
                for (k, l) in ui.wrap(r, 30.0, false, tw - ui.u(36), 3).into_iter().enumerate() {
                    if k == 0 {
                        ui.draw("•", m, y, 30.0, false, BLACK);
                    }
                    ui.draw(&l, m + ui.u(36), y, 30.0, false, BLACK);
                    y += ui.u(40);
                }
            }
            if c.level == Level::No {
                ui.draw(tr.cannot_install, m, y, 30.0, false, GREY);
                y += ui.u(40);
            }
        }
        y += ui.u(20);

        // buttons, progress, messages
        let bh = ui.u(96);
        if let Some((_, d, t)) = busy.filter(|b| b.0 == i) {
            let label = if t > 0 && d >= t { tr.installing } else { tr.downloading };
            ui.draw(label, m, y + ui.u(30), 32.0, true, BLACK);
            let bar = Rect::new(m, y + ui.u(56), tw, ui.u(40));
            ui.frame.outline(bar, ui.u(3).max(2), BLACK);
            let fw = if t > 0 { ((bar.w as u64 * d.min(t)) / t) as i32 } else { 0 };
            ui.frame.fill(Rect::new(bar.x, bar.y, fw, bar.h), BLACK);
            y += ui.u(130);
        } else if confirm {
            if !mf.user_dirs.is_empty() {
                ui.draw(tr.kept_folders, m, y + ui.u(30), 30.0, false, BLACK);
                y += ui.u(40);
                for d in &mf.user_dirs {
                    ui.draw(&format!("/mnt/ext1/{d}"), m + ui.u(36), y + ui.u(30), 30.0, false, GREY);
                    y += ui.u(40);
                }
                y += ui.u(20);
            }
            ui.button(Rect::new(m, y, tw, bh), tr.remove_app_only, Hit::RemoveKeep, true);
            y += bh + ui.u(20);
            if !mf.data_dirs.is_empty() {
                ui.button(Rect::new(m, y, tw, bh), tr.remove_with_settings, Hit::RemoveAll, false);
                y += bh + ui.u(20);
            }
            ui.button(Rect::new(m, y, tw, bh), tr.cancel, Hit::Cancel, false);
            y += bh + ui.u(20);
        } else if restart {
            ui.button(Rect::new(m, y, tw, bh), tr.restart_now, Hit::Exit, true);
            y += bh + ui.u(20);
        } else {
            let half = (tw - ui.u(24)) / 2;
            let mut x = m;
            if let Some(a) = action {
                let label = match a {
                    Action::Install => tr.install,
                    Action::Update => tr.update,
                    Action::Reinstall => tr.reinstall,
                };
                ui.button(Rect::new(x, y, half, bh), label, Hit::Action(i), a != Action::Reinstall);
                x += half + ui.u(24);
            }
            if installed && !is_self {
                ui.button(Rect::new(x, y, half, bh), tr.remove, Hit::Remove, false);
            }
            y += bh + ui.u(20);
        }
        if let Some((_, msg, err)) = notice {
            for l in ui.wrap(&msg, 30.0, err, tw, 4) {
                y += ui.u(40);
                ui.draw(&l, m, y, 30.0, err, BLACK);
            }
            y += ui.u(20);
        }

        // what's new
        let log = mf.changelog.get(lang);
        if !log.trim().is_empty() && y + ui.u(120) < body.bottom() {
            y += ui.u(40);
            ui.draw(&format!("{} ({})", tr.whats_new, mf.version), m, y, 32.0, true, BLACK);
            y += ui.u(44);
            let lines = ((body.bottom() - y) / ui.u(40)).max(1) as usize;
            for l in ui.wrap(log, 30.0, false, tw, lines) {
                ui.draw(&l, m, y, 30.0, false, BLACK);
                y += ui.u(40);
            }
        }
    }

    fn draw_device(&mut self, body: Rect) {
        let tr = self.tr();
        let d = self.cfg.device.clone();
        let fw = match &d.firmware {
            Some(v) if !d.firmware_text.is_empty() && d.firmware_text != v.to_string() => {
                format!("{v} ({})", d.firmware_text)
            }
            Some(v) => v.to_string(),
            None if !d.firmware_text.is_empty() => d.firmware_text.clone(),
            None => tr.unknown.into(),
        };
        let or_unknown = |s: String| if s.is_empty() { tr.unknown.to_string() } else { s };
        let rows: Vec<(&str, String)> = vec![
            (tr.model, or_unknown(d.model.clone())),
            (tr.firmware, fw),
            (tr.screen, format!("{} × {}", d.screen.0, d.screen.1)),
            (tr.color, tr.yes_no(d.color).into()),
            (tr.touch, tr.yes_no(d.touch).into()),
            (tr.glibc, d.glibc.as_ref().map(|v| v.to_string()).unwrap_or_else(|| tr.unknown.into())),
            (tr.store_version, env!("CARGO_PKG_VERSION").into()),
            (tr.catalog, self.cfg.catalog_url.clone()),
        ];
        let ui = &mut self.ui;
        let (m, tw) = (ui.u(40), body.w - 2 * ui.u(40));
        let mut y = body.y + ui.u(80);
        for (k, v) in rows {
            ui.draw(k, m, y, 28.0, false, GREY);
            y += ui.u(44);
            for l in ui.wrap(&v, 34.0, true, tw, 3) {
                ui.draw(&l, m, y, 34.0, true, BLACK);
                y += ui.u(44);
            }
            y += ui.u(22);
        }
    }
}

fn settings_path(l: &Layout) -> std::path::PathBuf {
    l.store_dir().join("settings.txt")
}

/// settings.txt holds `key=value` lines.
fn read_setting(l: &Layout, key: &str) -> Option<String> {
    let text = std::fs::read_to_string(settings_path(l)).ok()?;
    text.lines().find_map(|line| line.trim().strip_prefix(key)?.strip_prefix('=').map(|v| v.trim().to_string()))
}

fn write_setting(l: &Layout, key: &str, value: &str) {
    let mut lines: Vec<String> = std::fs::read_to_string(settings_path(l))
        .unwrap_or_default()
        .lines()
        .filter(|line| !line.trim().starts_with(&format!("{key}=")))
        .map(String::from)
        .collect();
    lines.push(format!("{key}={value}"));
    let _ = std::fs::create_dir_all(l.store_dir());
    let _ = std::fs::write(settings_path(l), lines.join("\n") + "\n");
}

/// The app list to use: catalog.txt in the store's settings folder overrides the default.
pub fn catalog_url(l: &Layout, default: String) -> String {
    std::fs::read_to_string(l.store_dir().join("catalog.txt"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or(default)
}
