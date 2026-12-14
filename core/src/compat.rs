//! Is an app compatible with this reader?
//!
//! The most reliable check is the list of libinkview.so functions an app calls: if the
//! firmware lacks one the app needs, it cannot start. That is checked with dlsym on the device,
//! so it reflects the real firmware rather than a guess from its version number. Firmware and
//! glibc versions, colour and touch are checked as well.

use crate::manifest::{ColorNeed, Requires, Text};
use crate::version::Version;

/// What the store knows about the reader. `None` means "could not find out"; unknown facts
/// never make an app incompatible.
#[derive(Clone, Debug, Default)]
pub struct Device {
    pub model: String,
    /// Raw `GetSoftwareVersion()` text.
    pub firmware_text: String,
    pub firmware: Option<Version>,
    pub glibc: Option<Version>,
    pub color: Option<bool>,
    pub touch: Option<bool>,
    pub screen: (i32, i32),
}

impl Device {
    /// PocketBook has no "is colour" call; colour models say so in their name
    /// ("PocketBook Verse Pro Color", "InkPad Color 3", "Era Color").
    pub fn color_from_model(model: &str) -> Option<bool> {
        if model.is_empty() {
            None
        } else {
            Some(model.to_ascii_lowercase().contains("color"))
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Ok,
    /// Works, but with something missing (shown with the reasons).
    Limited,
    No,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Reason {
    FirmwareTooOld { need: String, have: String },
    GlibcTooOld { need: String, have: String },
    MissingFunction(String),
    /// An optional function is missing; the text says what the user loses.
    MissingOptional(String, Text),
    NeedsColor,
    ColorRecommended,
    NeedsTouch,
}

impl Reason {
    pub fn level(&self) -> Level {
        match self {
            Reason::MissingOptional(..) | Reason::ColorRecommended => Level::Limited,
            _ => Level::No,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Compat {
    pub level: Level,
    pub reasons: Vec<Reason>,
}

/// `has_symbol` answers whether libinkview.so exports a function (None = cannot tell).
pub fn check(req: &Requires, dev: &Device, has_symbol: &dyn Fn(&str) -> Option<bool>) -> Compat {
    let mut reasons = Vec::new();
    if let (Some(need), Some(have)) = (req.min_firmware.as_deref().and_then(Version::parse), &dev.firmware) {
        if *have < need {
            reasons.push(Reason::FirmwareTooOld { need: need.to_string(), have: have.to_string() });
        }
    }
    if let (Some(need), Some(have)) = (req.min_glibc.as_deref().and_then(Version::parse), &dev.glibc) {
        if *have < need {
            reasons.push(Reason::GlibcTooOld { need: need.to_string(), have: have.to_string() });
        }
    }
    for s in &req.symbols {
        if has_symbol(s) == Some(false) {
            reasons.push(Reason::MissingFunction(s.clone()));
        }
    }
    for o in &req.optional_symbols {
        if has_symbol(&o.name) == Some(false) {
            reasons.push(Reason::MissingOptional(o.name.clone(), o.without.clone()));
        }
    }
    match (req.color, dev.color) {
        (ColorNeed::Required, Some(false)) => reasons.push(Reason::NeedsColor),
        (ColorNeed::Recommended, Some(false)) => reasons.push(Reason::ColorRecommended),
        _ => {}
    }
    if req.touch && dev.touch == Some(false) {
        reasons.push(Reason::NeedsTouch);
    }
    let level = reasons.iter().map(Reason::level).max().unwrap_or(Level::Ok);
    Compat { level, reasons }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::OptionalSymbol;

    fn dev() -> Device {
        Device {
            model: "PocketBook Verse Pro".into(),
            firmware: Version::parse("6.5"),
            glibc: Version::parse("2.23"),
            color: Some(false),
            touch: Some(true),
            ..Default::default()
        }
    }

    #[test]
    fn levels() {
        let all = |_: &str| Some(true);
        let mut r = Requires { min_firmware: Some("5.19".into()), ..Default::default() };
        assert_eq!(check(&r, &dev(), &all).level, Level::Ok);

        r.min_firmware = Some("6.8".into());
        assert_eq!(check(&r, &dev(), &all).level, Level::No);

        r.min_firmware = None;
        r.color = ColorNeed::Recommended;
        assert_eq!(check(&r, &dev(), &all).level, Level::Limited);
        r.color = ColorNeed::Required;
        assert_eq!(check(&r, &dev(), &all).level, Level::No);
    }

    #[test]
    fn symbols() {
        let r = Requires {
            symbols: vec!["InkViewMain".into()],
            optional_symbols: vec![OptionalSymbol { name: "OpenBook".into(), without: Text::Plain("x".into()) }],
            ..Default::default()
        };
        let no_open = |s: &str| Some(s != "OpenBook");
        let c = check(&r, &dev(), &no_open);
        assert_eq!(c.level, Level::Limited);
        let unknown = |_: &str| None;
        assert_eq!(check(&r, &dev(), &unknown).level, Level::Ok);
        let none = |_: &str| Some(false);
        assert_eq!(check(&r, &dev(), &none).level, Level::No);
    }

    #[test]
    fn color_model() {
        assert_eq!(Device::color_from_model("PocketBook Verse Pro Color"), Some(true));
        assert_eq!(Device::color_from_model("PocketBook 634"), Some(false));
        assert_eq!(Device::color_from_model(""), None);
    }
}
