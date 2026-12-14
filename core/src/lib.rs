//! Shared by the store app and the `bgstore-publish` tool: the catalog and manifest formats,
//! signatures, compatibility checks and the installer.

pub mod compat;
pub mod fetch;
pub mod install;
pub mod manifest;
pub mod sign;
pub mod version;

use manifest::{Catalog, CatalogEntry, Manifest};

/// The store's own GitHub repository ("owner/repo"). The catalog is read from its main branch,
/// and the store's own releases (self-updates) are published there.
pub const STORE_REPO: &str = "Sm1rfa/bgstore";

/// Where the store reads the list of apps from. A reader can use another list by putting
/// its URL into /mnt/ext1/system/config/bgstore/catalog.txt.
pub fn default_catalog_url() -> String {
    format!("https://raw.githubusercontent.com/{STORE_REPO}/main/catalog.json")
}

/// The store's own app id; its program file is replaced only when the store restarts.
pub const SELF_ID: &str = "bgstore";
/// The store's program, relative to the applications folder (the launcher is `bgstore.app`).
pub const SELF_BINARY: &str = "bgstore/bgstore";

/// Public keys whose signatures the store accepts on manifests (hex, Ed25519).
/// Make one with `bgstore-publish keygen`. More than one may be listed, so a new key can be
/// added in one release and the old one dropped in a later one.
/// The secret half is in ~/.bgstore/signing.key on the publisher's PC.
pub const TRUSTED_KEYS: &[&str] = &["7c8294805b36a53136b0bc6218f040a5328e568f5349fd86f55755fbfebdcf61"];

pub fn load_catalog(url: &str) -> Result<Catalog, String> {
    let bytes = fetch::get_bytes(url)?;
    // a file saved by Windows Notepad may start with a byte order mark
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    let c: Catalog = serde_json::from_slice(bytes).map_err(|e| format!("catalog: {e}"))?;
    if c.format > manifest::FORMAT {
        return Err("the app list is newer than this store understands; update the store".into());
    }
    Ok(c)
}

/// Download an app's manifest and its signature, and check both.
pub fn load_manifest(entry: &CatalogEntry, catalog_url: &str, trusted: &[&str]) -> Result<Manifest, String> {
    let url = entry.manifest_url(catalog_url).ok_or("catalog entry has neither \"github\" nor \"manifest\"")?;
    let bytes = fetch::get_bytes(&url)?;
    let sig = fetch::get_bytes(&format!("{url}.sig")).map_err(|e| format!("signature: {e}"))?;
    sign::verify(&bytes, &String::from_utf8_lossy(&sig), trusted)?;
    let m = Manifest::parse(&bytes)?;
    if m.id != entry.id {
        return Err(format!("manifest is for {:?}, not {:?}", m.id, entry.id));
    }
    Ok(m)
}
