//! Installing, updating and removing apps on the reader's storage.
//!
//! Layout on the reader (`root` = /mnt/ext1):
//! - `applications/`              the apps; package zips are unpacked here
//! - `system/config/bgstore/installed.json`   what the store installed (files, version)
//! - `system/config/bgstore/tmp/`  downloads in progress
//!
//! An install never leaves a half-written app behind: every file is first unpacked under a
//! temporary name and only renamed into place once the whole package has been unpacked.
//! Files that are in use (the store's own program) are written as `<name>.new` and swapped
//! in by the launcher script the next time the store starts.

use crate::manifest::{safe_rel_path, valid_data_dir, Manifest};
use crate::sign::sha256_hex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};

/// Largest single file the store will unpack (guards against broken or hostile zips).
const MAX_FILE: u64 = 256 << 20;
const PART: &str = ".bgpart";

#[derive(Clone, Debug)]
pub struct Layout {
    pub root: PathBuf,
}

impl Layout {
    pub fn new(root: impl Into<PathBuf>) -> Layout {
        Layout { root: root.into() }
    }
    pub fn apps(&self) -> PathBuf {
        self.root.join("applications")
    }
    pub fn store_dir(&self) -> PathBuf {
        self.root.join("system/config/bgstore")
    }
    pub fn tmp(&self) -> PathBuf {
        self.store_dir().join("tmp")
    }
    fn records_path(&self) -> PathBuf {
        self.store_dir().join("installed.json")
    }
    fn app_file(&self, rel: &str) -> PathBuf {
        self.apps().join(rel)
    }
    fn under_root(&self, rel: &str) -> PathBuf {
        self.root.join(rel.trim_end_matches('/'))
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Records {
    #[serde(default)]
    pub apps: BTreeMap<String, Record>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Record {
    pub version: String,
    pub main: String,
    /// Every file of the app, relative to the applications folder.
    pub files: Vec<String>,
    #[serde(default)]
    pub data_dirs: Vec<String>,
}

impl Records {
    pub fn load(l: &Layout) -> Records {
        std::fs::read(l.records_path())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, l: &Layout) -> Result<(), String> {
        let p = l.records_path();
        std::fs::create_dir_all(l.store_dir()).map_err(|e| e.to_string())?;
        let tmp = p.with_extension("json.tmp");
        let json = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &p).map_err(|e| e.to_string())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Installed {
    No,
    /// Installed by the store.
    Store(String),
    /// Copied by hand; the version is known if the file matches a published release.
    Manual(Option<String>),
    /// Not installed, but an app it replaces is (e.g. chitanka-lib for bglib).
    OldApp(String),
}

/// Find out whether (and how) the app in `m` is on the reader.
pub fn installed_state(l: &Layout, rec: &Records, m: &Manifest) -> Installed {
    if let Some(r) = rec.apps.get(&m.id) {
        if l.app_file(&r.main).exists() {
            return Installed::Store(r.version.clone());
        }
    }
    let main = l.app_file(&m.main);
    if main.is_file() {
        let version = std::fs::read(&main)
            .ok()
            .map(|b| sha256_hex(&b))
            .and_then(|h| m.known.iter().find(|k| k.sha256.eq_ignore_ascii_case(&h)))
            .map(|k| k.version.clone());
        return Installed::Manual(version);
    }
    for old in &m.replaces {
        let by_store = rec.apps.get(&old.id).is_some_and(|r| l.app_file(&r.main).exists());
        if by_store || l.app_file(&old.main).is_file() {
            return Installed::OldApp(old.id.clone());
        }
    }
    Installed::No
}

pub struct Outcome {
    /// Some files were written as `.new` and take effect when the store restarts.
    pub restart_needed: bool,
}

/// Install or update the app in `m` from a downloaded, already verified package zip.
/// `deferred` lists files (relative to the applications folder) that are in use right now
/// and must be written as `<file>.new` instead.
pub fn install(l: &Layout, m: &Manifest, zip_path: &Path, deferred: &[&str]) -> Result<Outcome, String> {
    let mut rec = Records::load(l);
    let replaced: BTreeSet<&str> = m.replaces.iter().map(|r| r.id.as_str()).collect();

    // Which files does the package have, and are they all safe to write?
    let file = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("package: {e}"))?;
    let mut names = Vec::new();
    for i in 0..zip.len() {
        let e = zip.by_index_raw(i).map_err(|e| format!("package: {e}"))?;
        if e.is_dir() {
            continue;
        }
        let name = e.name().to_string();
        if !safe_rel_path(&name) || name.ends_with(PART) {
            return Err(format!("package has an unsafe file name: {name:?}"));
        }
        if e.size() > MAX_FILE {
            return Err(format!("package file too big: {name}"));
        }
        for (id, r) in &rec.apps {
            if id != &m.id && !replaced.contains(id.as_str()) && r.files.iter().any(|f| f == &name) {
                return Err(format!("{name} belongs to another app ({id})"));
            }
        }
        names.push((i, name));
    }
    if !names.iter().any(|(_, n)| n == &m.main) {
        return Err(format!("package does not contain {}", m.main));
    }

    // Unpack everything under temporary names.
    let mut written: Vec<(PathBuf, PathBuf)> = Vec::new(); // (temporary, final)
    let mut restart_needed = false;
    let unpack = (|| -> Result<(), String> {
        for (i, name) in &names {
            let target = l.app_file(name);
            let is_deferred = deferred.contains(&name.as_str());
            let tmp = if is_deferred {
                restart_needed = true;
                PathBuf::from(format!("{}.new", target.display()))
            } else {
                PathBuf::from(format!("{}{PART}", target.display()))
            };
            if let Some(dir) = tmp.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            let mut entry = zip.by_index(*i).map_err(|e| e.to_string())?;
            let mut out = std::fs::File::create(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
            let n = std::io::copy(&mut (&mut entry).take(MAX_FILE + 1), &mut out).map_err(|e| e.to_string())?;
            if n > MAX_FILE {
                return Err(format!("package file too big: {name}"));
            }
            out.sync_all().map_err(|e| e.to_string())?;
            make_executable(&tmp);
            written.push((tmp, if is_deferred { PathBuf::new() } else { target }));
        }
        Ok(())
    })();
    if let Err(e) = unpack {
        for (tmp, _) in &written {
            let _ = std::fs::remove_file(tmp);
        }
        return Err(e);
    }

    // Move the new files into place.
    for (tmp, target) in &written {
        if target.as_os_str().is_empty() {
            continue; // deferred: stays as .new for the launcher
        }
        std::fs::rename(tmp, target).map_err(|e| format!("{}: {e}", target.display()))?;
    }
    let new_files: Vec<String> = names.into_iter().map(|(_, n)| n).collect();

    // Files of the previous version that the new one no longer has.
    if let Some(old) = rec.apps.get(&m.id) {
        let stale: Vec<String> = old.files.iter().filter(|f| !new_files.contains(f)).cloned().collect();
        remove_files(l, &stale);
    }

    // Take over apps this one replaces: remove their program, move their settings.
    for r in &m.replaces {
        let old_files = match rec.apps.remove(&r.id) {
            Some(old) => old.files,
            None => vec![r.main.clone()],
        };
        let old_files: Vec<String> = old_files.into_iter().filter(|f| !new_files.contains(f)).collect();
        remove_files(l, &old_files);
        if let (Some(new_dir), Some(old_dir)) = (m.data_dirs.first(), r.data_dirs.first()) {
            let (new_dir, old_dir) = (l.under_root(new_dir), l.under_root(old_dir));
            if old_dir.is_dir() && !new_dir.exists() {
                let _ = std::fs::rename(&old_dir, &new_dir);
            }
        }
    }

    rec.apps.insert(
        m.id.clone(),
        Record { version: m.version.clone(), main: m.main.clone(), files: new_files, data_dirs: m.data_dirs.clone() },
    );
    rec.save(l)?;
    Ok(Outcome { restart_needed })
}

/// Remove an app. Its settings folders go too only if `settings` is true; the user's own
/// folders (downloaded books…) are never touched. `m` is the app's manifest if the catalog
/// still has it (needed for hand-installed copies, which have no record).
pub fn remove(l: &Layout, id: &str, m: Option<&Manifest>, settings: bool) -> Result<(), String> {
    let mut rec = Records::load(l);
    let (files, data_dirs) = match rec.apps.remove(id) {
        Some(r) => (r.files, r.data_dirs),
        None => match m {
            Some(m) => (vec![m.main.clone()], m.data_dirs.clone()),
            None => return Err(format!("{id} is not installed")),
        },
    };
    remove_files(l, &files);
    if settings {
        for d in data_dirs.iter().filter(|d| valid_data_dir(d)) {
            let p = l.under_root(d);
            if p.is_dir() {
                std::fs::remove_dir_all(&p).map_err(|e| format!("{}: {e}", p.display()))?;
            }
        }
    }
    rec.save(l)
}

/// Delete files in the applications folder, then any folders they leave empty.
fn remove_files(l: &Layout, files: &[String]) {
    let apps = l.apps();
    for f in files.iter().filter(|f| safe_rel_path(f)) {
        let p = l.app_file(f);
        let _ = std::fs::remove_file(&p);
        let _ = std::fs::remove_file(format!("{}.new", p.display()));
        let mut dir = p.parent().map(Path::to_path_buf);
        while let Some(d) = dir {
            if d == apps || !d.starts_with(&apps) || std::fs::remove_dir(&d).is_err() {
                break; // not empty, or reached the applications folder
            }
            dir = d.parent().map(Path::to_path_buf);
        }
    }
}

#[cfg(unix)]
fn make_executable(p: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755));
}

#[cfg(not(unix))]
fn make_executable(_: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{Known, Package, Replaces, Requires, Text};
    use std::io::Write;

    fn tmpdir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("bgstore-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn make_zip(path: &Path, files: &[(&str, &[u8])]) {
        let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for (name, data) in files {
            z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(data).unwrap();
        }
        z.finish().unwrap();
    }

    fn manifest(id: &str, version: &str, main: &str) -> Manifest {
        Manifest {
            format: 1,
            id: id.into(),
            name: Text::Plain(id.into()),
            summary: Text::default(),
            version: version.into(),
            released: String::new(),
            changelog: Text::default(),
            package: Package { url: String::new(), sha256: "0".repeat(64), size: 0 },
            main: main.into(),
            data_dirs: vec![format!("system/config/{id}")],
            user_dirs: vec![],
            replaces: vec![],
            requires: Requires::default(),
            known: vec![],
        }
    }

    #[test]
    fn install_update_remove() {
        let root = tmpdir("iur");
        let l = Layout::new(&root);
        let z = root.join("p.zip");
        let m1 = manifest("demo", "1.0.0", "demo.app");

        make_zip(&z, &[("demo.app", b"v1"), ("demo/extra.txt", b"x")]);
        assert_eq!(installed_state(&l, &Records::load(&l), &m1), Installed::No);
        install(&l, &m1, &z, &[]).unwrap();
        assert_eq!(std::fs::read(l.apps().join("demo.app")).unwrap(), b"v1");
        assert_eq!(installed_state(&l, &Records::load(&l), &m1), Installed::Store("1.0.0".into()));

        // update: extra.txt is gone in 2.0, so it is removed with its folder
        let m2 = manifest("demo", "2.0.0", "demo.app");
        make_zip(&z, &[("demo.app", b"v2")]);
        install(&l, &m2, &z, &[]).unwrap();
        assert_eq!(std::fs::read(l.apps().join("demo.app")).unwrap(), b"v2");
        assert!(!l.apps().join("demo").exists());
        assert_eq!(installed_state(&l, &Records::load(&l), &m2), Installed::Store("2.0.0".into()));

        // remove, keeping settings
        std::fs::create_dir_all(root.join("system/config/demo")).unwrap();
        remove(&l, "demo", Some(&m2), false).unwrap();
        assert!(!l.apps().join("demo.app").exists());
        assert!(root.join("system/config/demo").exists());
        assert_eq!(installed_state(&l, &Records::load(&l), &m2), Installed::No);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn manual_copy_and_replacement() {
        let root = tmpdir("manual");
        let l = Layout::new(&root);
        std::fs::create_dir_all(l.apps()).unwrap();
        std::fs::write(l.apps().join("chitanka.app"), b"old build").unwrap();
        std::fs::create_dir_all(root.join("system/config/chitanka-lib")).unwrap();
        std::fs::write(root.join("system/config/chitanka-lib/state.txt"), b"set lang bg").unwrap();

        let mut old = manifest("chitanka-lib", "0.2.0", "chitanka.app");
        old.known = vec![Known { version: "0.1.0".into(), sha256: sha256_hex(b"old build") }];
        assert_eq!(installed_state(&l, &Records::load(&l), &old), Installed::Manual(Some("0.1.0".into())));

        let mut new = manifest("bglib", "1.0.0", "bglib.app");
        new.replaces = vec![Replaces {
            id: "chitanka-lib".into(),
            main: "chitanka.app".into(),
            data_dirs: vec!["system/config/chitanka-lib".into()],
        }];
        assert_eq!(installed_state(&l, &Records::load(&l), &new), Installed::OldApp("chitanka-lib".into()));

        let z = root.join("p.zip");
        make_zip(&z, &[("bglib.app", b"new")]);
        install(&l, &new, &z, &[]).unwrap();
        assert!(!l.apps().join("chitanka.app").exists());
        assert_eq!(std::fs::read(root.join("system/config/bglib/state.txt")).unwrap(), b"set lang bg");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn deferred_and_unsafe() {
        let root = tmpdir("deferred");
        let l = Layout::new(&root);
        let z = root.join("p.zip");
        let m = manifest("bgstore", "1.0.0", "bgstore.app");
        make_zip(&z, &[("bgstore.app", b"script"), ("bgstore/bgstore", b"bin")]);
        let o = install(&l, &m, &z, &["bgstore/bgstore"]).unwrap();
        assert!(o.restart_needed);
        assert!(l.apps().join("bgstore/bgstore.new").exists());
        assert!(!l.apps().join("bgstore/bgstore").exists());

        make_zip(&z, &[("../evil.app", b"x")]);
        assert!(install(&l, &manifest("evil", "1.0.0", "evil.app"), &z, &[]).is_err());

        // a file that belongs to another app is refused
        make_zip(&z, &[("bgstore.app", b"x"), ("other.app", b"y")]);
        assert!(install(&l, &manifest("other", "1.0.0", "other.app"), &z, &[]).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }
}
