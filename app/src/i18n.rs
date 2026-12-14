//! Interface texts in English and Bulgarian. App names, summaries and changelogs come from
//! each app's manifest, which carries its own translations.

use bgstore_core::compat::Reason;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    Bg,
}

impl Lang {
    /// Parse a language code such as "bg", "bg_BG", "en-US", "bulgarian". Unknown codes give None.
    pub fn from_code(code: &str) -> Option<Lang> {
        let c = code.trim().to_ascii_lowercase();
        if c.starts_with("bg") || c.starts_with("bul") {
            Some(Lang::Bg)
        } else if c.starts_with("en") {
            Some(Lang::En)
        } else {
            None
        }
    }
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Bg => "bg",
        }
    }
}

pub struct Tr {
    pub title: &'static str,
    pub apps: &'static str,
    pub device: &'static str,
    pub refresh: &'static str,
    pub exit: &'static str,
    pub lang_button: &'static str,
    pub back: &'static str,
    pub connecting: &'static str,
    pub loading: &'static str,
    pub load_failed: &'static str,
    pub retry: &'static str,
    pub no_apps: &'static str,
    pub install: &'static str,
    pub update: &'static str,
    pub reinstall: &'static str,
    pub remove: &'static str,
    pub remove_app_only: &'static str,
    pub remove_with_settings: &'static str,
    pub cancel: &'static str,
    pub installed: &'static str,
    pub not_installed: &'static str,
    pub installed_by_hand: &'static str,
    pub unknown_version: &'static str,
    pub available: &'static str,
    pub up_to_date: &'static str,
    pub replaces_old: &'static str,
    pub compatible: &'static str,
    pub limited: &'static str,
    pub incompatible: &'static str,
    pub cannot_install: &'static str,
    pub downloading: &'static str,
    pub installing: &'static str,
    pub done_installed: &'static str,
    pub done_removed: &'static str,
    pub failed: &'static str,
    pub restart_needed: &'static str,
    pub restart_now: &'static str,
    pub whats_new: &'static str,
    pub kept_folders: &'static str,
    pub size: &'static str,
    pub app_failed: &'static str,
    pub model: &'static str,
    pub firmware: &'static str,
    pub screen: &'static str,
    pub color: &'static str,
    pub touch: &'static str,
    pub glibc: &'static str,
    pub store_version: &'static str,
    pub catalog: &'static str,
    pub yes: &'static str,
    pub no: &'static str,
    pub unknown: &'static str,
    page: &'static str,
}

static EN: Tr = Tr {
    title: "BG Store",
    apps: "Apps",
    device: "This reader",
    refresh: "Refresh",
    exit: "Exit",
    lang_button: "EN",
    back: "‹ Back",
    connecting: "Connecting to the network…",
    loading: "Loading the app list…",
    load_failed: "Could not load the app list",
    retry: "Try again",
    no_apps: "No apps in the list",
    install: "Install",
    update: "Update",
    reinstall: "Reinstall",
    remove: "Remove",
    remove_app_only: "Remove, keep settings",
    remove_with_settings: "Remove with settings",
    cancel: "Cancel",
    installed: "Installed",
    not_installed: "Not installed",
    installed_by_hand: "Installed by hand",
    unknown_version: "version unknown",
    available: "available",
    up_to_date: "up to date",
    replaces_old: "Replaces",
    compatible: "Compatible",
    limited: "Works with limits",
    incompatible: "Not compatible",
    cannot_install: "Cannot be installed on this reader",
    downloading: "Downloading…",
    installing: "Installing…",
    done_installed: "Installed. If it is not in Applications yet, restart the reader.",
    done_removed: "Removed.",
    failed: "Failed:",
    restart_needed: "The store was updated. Restart it to finish.",
    restart_now: "Close the store",
    whats_new: "What's new",
    kept_folders: "Your files stay on the reader:",
    size: "Size",
    app_failed: "Could not read this app's release",
    model: "Model",
    firmware: "Firmware",
    screen: "Screen",
    color: "Colour screen",
    touch: "Touch screen",
    glibc: "System library (glibc)",
    store_version: "Store version",
    catalog: "App list",
    yes: "yes",
    no: "no",
    unknown: "unknown",
    page: "Page",
};

static BG: Tr = Tr {
    title: "БГ Магазин",
    apps: "Приложения",
    device: "Този четец",
    refresh: "Обнови",
    exit: "Изход",
    lang_button: "БГ",
    back: "‹ Назад",
    connecting: "Свързване с мрежата…",
    loading: "Зареждане на списъка…",
    load_failed: "Списъкът не можа да се зареди",
    retry: "Опитай пак",
    no_apps: "Няма приложения в списъка",
    install: "Инсталирай",
    update: "Обнови",
    reinstall: "Преинсталирай",
    remove: "Премахни",
    remove_app_only: "Премахни, запази настройките",
    remove_with_settings: "Премахни и настройките",
    cancel: "Отказ",
    installed: "Инсталирано",
    not_installed: "Не е инсталирано",
    installed_by_hand: "Инсталирано ръчно",
    unknown_version: "неизвестна версия",
    available: "налична",
    up_to_date: "последна версия",
    replaces_old: "Заменя",
    compatible: "Съвместимо",
    limited: "Работи с ограничения",
    incompatible: "Несъвместимо",
    cannot_install: "Не може да се инсталира на този четец",
    downloading: "Изтегляне…",
    installing: "Инсталиране…",
    done_installed: "Инсталирано. Ако още не е в „Приложения“, рестартирайте четеца.",
    done_removed: "Премахнато.",
    failed: "Грешка:",
    restart_needed: "Магазинът е обновен. Пуснете го отново, за да завърши.",
    restart_now: "Затвори магазина",
    whats_new: "Какво е новото",
    kept_folders: "Вашите файлове остават на четеца:",
    size: "Размер",
    app_failed: "Изданието на това приложение не можа да се прочете",
    model: "Модел",
    firmware: "Фърмуер",
    screen: "Екран",
    color: "Цветен екран",
    touch: "Сензорен екран",
    glibc: "Системна библиотека (glibc)",
    store_version: "Версия на магазина",
    catalog: "Списък с приложения",
    yes: "да",
    no: "не",
    unknown: "неизвестно",
    page: "Стр.",
};

impl Tr {
    pub fn get(lang: Lang) -> &'static Tr {
        match lang {
            Lang::En => &EN,
            Lang::Bg => &BG,
        }
    }

    fn bg(&self) -> bool {
        std::ptr::eq(self, &BG)
    }

    pub fn page_of(&self, p: usize, total: usize) -> String {
        format!("{} {p} / {total}", self.page)
    }

    pub fn yes_no(&self, v: Option<bool>) -> &'static str {
        match v {
            Some(true) => self.yes,
            Some(false) => self.no,
            None => self.unknown,
        }
    }

    pub fn size_mb(&self, bytes: u64) -> String {
        let mb = bytes as f64 / (1024.0 * 1024.0);
        let s = if mb >= 10.0 { format!("{mb:.0}") } else { format!("{mb:.1}") };
        if self.bg() {
            format!("{} МБ", s.replace('.', ","))
        } else {
            format!("{s} MB")
        }
    }

    /// One compatibility problem, in words.
    pub fn reason(&self, r: &Reason, lang: Lang) -> String {
        let bg = self.bg();
        match r {
            Reason::FirmwareTooOld { need, have } => {
                if bg {
                    format!("Нужен е фърмуер {need} или по-нов (този четец има {have})")
                } else {
                    format!("Needs firmware {need} or newer (this reader has {have})")
                }
            }
            Reason::GlibcTooOld { need, have } => {
                if bg {
                    format!("Нужна е glibc {need} или по-нова (тук: {have})")
                } else {
                    format!("Needs glibc {need} or newer (here: {have})")
                }
            }
            Reason::MissingFunction(f) => {
                if bg {
                    format!("Фърмуерът няма функцията {f}, без която приложението не тръгва")
                } else {
                    format!("The firmware lacks {f}, which the app needs to start")
                }
            }
            Reason::MissingOptional(_, without) => without.get(lang.code()).to_string(),
            Reason::NeedsColor => {
                if bg { "Нужен е цветен екран".into() } else { "Needs a colour screen".into() }
            }
            Reason::ColorRecommended => {
                if bg {
                    "Направено е за цветен екран; тук ще е черно-бяло".into()
                } else {
                    "Made for colour screens; it will be black and white here".into()
                }
            }
            Reason::NeedsTouch => {
                if bg { "Нужен е сензорен екран".into() } else { "Needs a touch screen".into() }
            }
        }
    }
}
