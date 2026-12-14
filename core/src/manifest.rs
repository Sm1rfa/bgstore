//! The two files the store reads:
//!
//! - **catalog.json** — which apps the store offers, and where each one's manifest is. Kept in
//!   the store's own GitHub repository and edited by hand. It holds no code or hashes, so it is
//!   not signed: it can only point at manifests, and those must carry a valid signature.
//! - **manifest.json** (+ `manifest.json.sig`) — one app's latest release: version, package URL
//!   and SHA-256, requirements, texts. Made and signed by `bgstore-publish` and attached to the
//!   app's GitHub release, so the newest one is always at
//!   `https://github.com/<owner>/<repo>/releases/latest/download/manifest.json`.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const FORMAT: u32 = 1;

/// Text in several languages ({"en": "...", "bg": "..."}) or one plain string.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum Text {
    Plain(String),
    Lang(BTreeMap<String, String>),
}

impl Default for Text {
    fn default() -> Self {
        Text::Plain(String::new())
    }
}

impl Text {
    /// The text in `lang`, else English, else any language there is.
    pub fn get(&self, lang: &str) -> &str {
        match self {
            Text::Plain(s) => s,
            Text::Lang(m) => m
                .get(lang)
                .or_else(|| m.get("en"))
                .or_else(|| m.values().next())
                .map(|s| s.as_str())
                .unwrap_or(""),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Catalog {
    #[serde(default = "format1")]
    pub format: u32,
    pub apps: Vec<CatalogEntry>,
}

fn format1() -> u32 {
    FORMAT
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CatalogEntry {
    pub id: String,
    /// "owner/repo" on GitHub: the manifest is taken from the repository's latest release.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub github: Option<String>,
    /// Or a direct manifest URL (or a path relative to the catalog, for testing).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest: Option<String>,
}

impl CatalogEntry {
    pub fn manifest_url(&self, catalog_url: &str) -> Option<String> {
        if let Some(m) = &self.manifest {
            return Some(resolve(catalog_url, m));
        }
        self.github.as_ref().map(|r| github_latest(r, "manifest.json"))
    }
}

/// URL of a file attached to the latest release of a GitHub repository. It is an ordinary
/// download (a redirect to GitHub's file storage), not the GitHub API, so it has no rate limit.
pub fn github_latest(repo: &str, file: &str) -> String {
    format!("https://github.com/{}/releases/latest/download/{file}", repo.trim_matches('/'))
}

/// URL of a file attached to a tagged GitHub release.
pub fn github_release(repo: &str, tag: &str, file: &str) -> String {
    format!("https://github.com/{}/releases/download/{tag}/{file}", repo.trim_matches('/'))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Manifest {
    #[serde(default = "format1")]
    pub format: u32,
    pub id: String,
    pub name: Text,
    #[serde(default)]
    pub summary: Text,
    pub version: String,
    #[serde(default)]
    pub released: String,
    #[serde(default)]
    pub changelog: Text,
    pub package: Package,
    /// The program file, relative to the applications folder (e.g. "chitanka.app").
    /// Used to recognise copies that were installed by hand.
    pub main: String,
    /// Settings folders, relative to /mnt/ext1, always under "system/config/".
    /// Removed only when the user asks to remove settings too.
    #[serde(default)]
    pub data_dirs: Vec<String>,
    /// Folders with the user's own files (downloaded books…), relative to /mnt/ext1.
    /// Never removed; only mentioned when the app is removed.
    #[serde(default)]
    pub user_dirs: Vec<String>,
    /// Older apps this one takes over (e.g. "chitanka-lib" → "bglib").
    #[serde(default)]
    pub replaces: Vec<Replaces>,
    #[serde(default)]
    pub requires: Requires,
    /// SHA-256 of `main` in earlier releases, to tell the version of a hand-installed copy.
    #[serde(default)]
    pub known: Vec<Known>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Package {
    pub url: String,
    pub sha256: String,
    pub size: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Replaces {
    pub id: String,
    /// The old program file, relative to the applications folder.
    pub main: String,
    /// The old settings folder; moved to this app's first data dir if that does not exist yet.
    #[serde(default)]
    pub data_dirs: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Known {
    pub version: String,
    pub sha256: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Requires {
    /// Lowest firmware, e.g. "5.19".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_firmware: Option<String>,
    /// Lowest glibc of the reader (the apps are built against 2.17).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_glibc: Option<String>,
    /// libinkview.so functions the app cannot start without.
    #[serde(default)]
    pub symbols: Vec<String>,
    /// Functions the app can do without, and what the user loses then.
    #[serde(default)]
    pub optional_symbols: Vec<OptionalSymbol>,
    #[serde(default)]
    pub color: ColorNeed,
    #[serde(default)]
    pub touch: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OptionalSymbol {
    pub name: String,
    pub without: Text,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ColorNeed {
    #[default]
    None,
    Recommended,
    Required,
}

impl Manifest {
    pub fn parse(bytes: &[u8]) -> Result<Manifest, String> {
        let m: Manifest = serde_json::from_slice(bytes).map_err(|e| format!("manifest: {e}"))?;
        m.validate()?;
        Ok(m)
    }

    /// Reject manifests that could make the installer touch the wrong files.
    pub fn validate(&self) -> Result<(), String> {
        if self.format > FORMAT {
            return Err(format!("manifest format {} is newer than this store understands; update the store", self.format));
        }
        if !valid_id(&self.id) {
            return Err(format!("bad app id {:?}", self.id));
        }
        if crate::version::Version::parse(&self.version).is_none() {
            return Err(format!("bad version {:?}", self.version));
        }
        if !safe_rel_path(&self.main) {
            return Err(format!("bad main file {:?}", self.main));
        }
        if self.package.sha256.len() != 64 || !self.package.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("bad package sha256".into());
        }
        for d in self.data_dirs.iter().chain(self.replaces.iter().flat_map(|r| r.data_dirs.iter())) {
            if !valid_data_dir(d) {
                return Err(format!("data dir {d:?} must be a folder inside system/config/"));
            }
        }
        for d in &self.user_dirs {
            if !safe_rel_path(d) {
                return Err(format!("bad user dir {d:?}"));
            }
        }
        for r in &self.replaces {
            if !valid_id(&r.id) || !safe_rel_path(&r.main) {
                return Err(format!("bad replaces entry {:?}", r.id));
            }
        }
        Ok(())
    }
}

pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// A relative path with plain components only: no "..", no root, no drive, no backslashes.
pub fn safe_rel_path(p: &str) -> bool {
    !p.is_empty()
        && !p.starts_with('/')
        && !p.contains('\\')
        && !p.contains(':')
        && p.split('/').all(|c| !c.is_empty() && c != "." && c != "..")
}

/// Settings folders must be strictly inside system/config/, so a mistake in a manifest can
/// never make "remove settings" delete anything else.
pub fn valid_data_dir(p: &str) -> bool {
    let p = p.trim_end_matches('/');
    safe_rel_path(p) && p.starts_with("system/config/") && p.split('/').count() >= 3
}

/// Resolve `rel` against `base` (a URL or a local file path).
pub fn resolve(base: &str, rel: &str) -> String {
    if rel.contains("://") || rel.starts_with('/') || rel.as_bytes().get(1) == Some(&b':') {
        return rel.to_string();
    }
    let cut = base.rfind(['/', '\\']).map(|i| i + 1).unwrap_or(0);
    format!("{}{rel}", &base[..cut])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths() {
        assert!(safe_rel_path("bgstore/bgstore"));
        assert!(!safe_rel_path("../x"));
        assert!(!safe_rel_path("/etc/x"));
        assert!(!safe_rel_path("a//b"));
        assert!(!safe_rel_path("C:x"));
        assert!(valid_data_dir("system/config/chitanka-lib"));
        assert!(!valid_data_dir("system/config"));
        assert!(!valid_data_dir("system/config/"));
        assert!(!valid_data_dir("Books"));
    }

    #[test]
    fn urls() {
        assert_eq!(resolve("https://a.b/x/catalog.json", "m/manifest.json"), "https://a.b/x/m/manifest.json");
        assert_eq!(resolve("C:\\repo\\catalog.json", "m/manifest.json"), "C:\\repo\\m/manifest.json");
        assert_eq!(resolve("https://a.b/x/c.json", "https://z/m.json"), "https://z/m.json");
        assert_eq!(
            github_latest("me/app", "manifest.json"),
            "https://github.com/me/app/releases/latest/download/manifest.json"
        );
    }

    #[test]
    fn text() {
        let t: Text = serde_json::from_str(r#"{"en":"Hi","bg":"Здрасти"}"#).unwrap();
        assert_eq!(t.get("bg"), "Здрасти");
        assert_eq!(t.get("de"), "Hi");
        let p: Text = serde_json::from_str(r#""Hi""#).unwrap();
        assert_eq!(p.get("bg"), "Hi");
    }
}
