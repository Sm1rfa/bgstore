//! bgstore-publish — makes signed releases for the PocketBook BG Store.
//!
//! ```text
//! bgstore-publish keygen  [--key FILE]
//! bgstore-publish pubkey  [--key FILE]
//! bgstore-publish release --meta store.json --version 0.2.0 --file dist/chitanka.app
//!                         [--file SRC=PATH/IN/PACKAGE]... [--github OWNER/REPO] [--tag v0.2.0]
//!                         [--url-prefix URL-OR-DIR] [--previous URL-OR-FILE] [--out DIR] [--key FILE]
//! bgstore-publish sign    FILE [--key FILE]
//! bgstore-publish verify  FILE [--pubkey HEX]
//! ```
//!
//! `release` writes three files to the output folder (default `release/`):
//! `<id>-<version>.zip`, `manifest.json` and `manifest.json.sig`. Attach all three to the
//! GitHub release `v<version>` of the app's repository; the store finds the newest
//! manifest through `releases/latest/download/manifest.json`.
//!
//! The secret key is kept outside every repository, by default in `~/.bgstore/signing.key`.

use bgstore_core::manifest::{github_latest, github_release, resolve, Known, Manifest};
use bgstore_core::sign;
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.first().map(String::as_str) {
        Some("keygen") => keygen(&args[1..]),
        Some("pubkey") => pubkey(&args[1..]),
        Some("release") => release(&args[1..]),
        Some("sign") => sign_file(&args[1..]),
        Some("verify") => verify_file(&args[1..]),
        _ => {
            eprintln!("{}", USAGE);
            std::process::exit(2);
        }
    };
    if let Err(e) = r {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

const USAGE: &str = "usage:
  bgstore-publish keygen  [--key FILE]            make a signing key (default ~/.bgstore/signing.key)
  bgstore-publish pubkey  [--key FILE]            print the public key for bgstore-core's TRUSTED_KEYS
  bgstore-publish release --meta store.json --version X.Y.Z --file SRC[=PATH] ...
                          [--github OWNER/REPO] [--tag vX.Y.Z] [--url-prefix URL-OR-DIR]
                          [--previous URL-OR-FILE] [--out DIR] [--key FILE]
  bgstore-publish sign    FILE [--key FILE]       write FILE.sig
  bgstore-publish verify  FILE [--pubkey HEX]     check FILE.sig";

/// `--name value` options; repeated options keep every value. Bare words are positional.
struct Opts {
    pairs: Vec<(String, String)>,
    positional: Vec<String>,
}

impl Opts {
    fn parse(args: &[String]) -> Result<Opts, String> {
        let mut o = Opts { pairs: Vec::new(), positional: Vec::new() };
        let mut it = args.iter();
        while let Some(a) = it.next() {
            if let Some(name) = a.strip_prefix("--") {
                let v = it.next().ok_or(format!("--{name} needs a value"))?;
                o.pairs.push((name.to_string(), v.clone()));
            } else {
                o.positional.push(a.clone());
            }
        }
        Ok(o)
    }
    fn get(&self, name: &str) -> Option<&str> {
        self.pairs.iter().rev().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }
    fn all(&self, name: &str) -> Vec<&str> {
        self.pairs.iter().filter(|(n, _)| n == name).map(|(_, v)| v.as_str()).collect()
    }
    fn need(&self, name: &str) -> Result<&str, String> {
        self.get(name).ok_or(format!("--{name} is required"))
    }
}

fn default_key_path() -> PathBuf {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).unwrap_or_default();
    PathBuf::from(home).join(".bgstore").join("signing.key")
}

fn key_path(o: &Opts) -> PathBuf {
    o.get("key")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("BGSTORE_KEY").map(PathBuf::from))
        .unwrap_or_else(default_key_path)
}

fn read_key(o: &Opts) -> Result<String, String> {
    let p = key_path(o);
    std::fs::read_to_string(&p)
        .map(|s| s.trim().to_string())
        .map_err(|e| format!("cannot read the signing key {}: {e} (make one with `bgstore-publish keygen`)", p.display()))
}

fn keygen(args: &[String]) -> Result<(), String> {
    let o = Opts::parse(args)?;
    let p = key_path(&o);
    if p.exists() {
        return Err(format!("{} already exists; not overwriting it", p.display()));
    }
    let mut seed = [0u8; 32];
    getrandom::getrandom(&mut seed).map_err(|e| e.to_string())?;
    let secret = sign::to_hex(&seed);
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    std::fs::write(&p, format!("{secret}\n")).map_err(|e| e.to_string())?;
    println!("secret key written to {}", p.display());
    println!("Keep a backup of it somewhere safe and never commit it.");
    println!("public key (put it into TRUSTED_KEYS in core/src/lib.rs):");
    println!("{}", sign::public_key(&secret)?);
    Ok(())
}

fn pubkey(args: &[String]) -> Result<(), String> {
    let o = Opts::parse(args)?;
    println!("{}", sign::public_key(&read_key(&o)?)?);
    Ok(())
}

fn sign_file(args: &[String]) -> Result<(), String> {
    let o = Opts::parse(args)?;
    let f = o.positional.first().ok_or("which file?")?;
    let data = std::fs::read(f).map_err(|e| format!("{f}: {e}"))?;
    let sig = sign::sign(&data, &read_key(&o)?)?;
    std::fs::write(format!("{f}.sig"), format!("{sig}\n")).map_err(|e| e.to_string())?;
    println!("wrote {f}.sig");
    Ok(())
}

fn verify_file(args: &[String]) -> Result<(), String> {
    let o = Opts::parse(args)?;
    let f = o.positional.first().ok_or("which file?")?;
    let data = std::fs::read(f).map_err(|e| format!("{f}: {e}"))?;
    let sig = std::fs::read_to_string(format!("{f}.sig")).map_err(|e| format!("{f}.sig: {e}"))?;
    let keys: Vec<&str> = match o.get("pubkey") {
        Some(k) => vec![k],
        None => bgstore_core::TRUSTED_KEYS.to_vec(),
    };
    sign::verify(&data, &sig, &keys)?;
    println!("signature OK");
    Ok(())
}

fn release(args: &[String]) -> Result<(), String> {
    let o = Opts::parse(args)?;
    let secret = read_key(&o)?;
    let version = o.need("version")?.trim_start_matches('v').to_string();
    let meta_path = o.need("meta")?;
    let meta: Value = serde_json::from_slice(&std::fs::read(meta_path).map_err(|e| format!("{meta_path}: {e}"))?)
        .map_err(|e| format!("{meta_path}: {e}"))?;
    let Value::Object(mut man) = meta else { return Err(format!("{meta_path} must be a JSON object")) };
    let id = man.get("id").and_then(Value::as_str).ok_or("store.json needs \"id\"")?.to_string();
    let main = man.get("main").and_then(Value::as_str).ok_or("store.json needs \"main\"")?.to_string();
    let out = PathBuf::from(o.get("out").unwrap_or("release"));
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;

    // 1. the package
    let files = o.all("file");
    if files.is_empty() {
        return Err("give the app's files with --file SRC[=PATH/IN/PACKAGE]".into());
    }
    let zip_name = format!("{id}-{version}.zip");
    let zip_path = out.join(&zip_name);
    let main_hash = make_zip(&zip_path, &files, &main)?;
    let zip_bytes = std::fs::read(&zip_path).map_err(|e| e.to_string())?;

    // 2. where the package will be downloaded from
    let tag = o.get("tag").map(String::from).unwrap_or_else(|| format!("v{version}"));
    let github = o.get("github");
    let url = match (o.get("url-prefix"), github) {
        (Some(prefix), _) => resolve(&format!("{}/", prefix.trim_end_matches(['/', '\\'])), &zip_name),
        (None, Some(repo)) => github_release(repo, &tag, &zip_name),
        (None, None) => return Err("give --github OWNER/REPO (or --url-prefix for testing)".into()),
    };

    // 3. hashes of earlier releases, so hand-installed copies can be recognised
    let previous = o.get("previous").map(String::from).or_else(|| github.map(|r| github_latest(r, "manifest.json")));
    let mut known: Vec<Known> = Vec::new();
    if let Some(src) = &previous {
        match bgstore_core::fetch::get_bytes(src).and_then(|b| Manifest::parse(&b)) {
            Ok(prev) => known = prev.known,
            Err(e) => println!("(no earlier release read from {src}: {e})"),
        }
    }
    known.retain(|k| k.version != version && !k.sha256.eq_ignore_ascii_case(&main_hash));
    known.push(Known { version: version.clone(), sha256: main_hash });

    // 4. the manifest
    man.insert("format".into(), json!(bgstore_core::manifest::FORMAT));
    man.insert("version".into(), json!(version));
    man.insert("released".into(), json!(today()));
    man.insert("package".into(), json!({ "url": url, "sha256": sign::sha256_hex(&zip_bytes), "size": zip_bytes.len() }));
    man.insert("known".into(), serde_json::to_value(&known).map_err(|e| e.to_string())?);
    let text = serde_json::to_string_pretty(&Value::Object(man)).map_err(|e| e.to_string())? + "\n";
    Manifest::parse(text.as_bytes())?; // the same checks the store makes
    let man_path = out.join("manifest.json");
    std::fs::write(&man_path, &text).map_err(|e| e.to_string())?;
    let sig = sign::sign(text.as_bytes(), &secret)?;
    std::fs::write(out.join("manifest.json.sig"), format!("{sig}\n")).map_err(|e| e.to_string())?;

    println!("{id} {version}");
    println!("  {}", zip_path.display());
    println!("  {}", man_path.display());
    println!("  {}", out.join("manifest.json.sig").display());
    println!("package URL: {url}");
    if github.is_some() {
        println!("Attach these three files to the GitHub release {tag}.");
    }
    Ok(())
}

/// Zip the files; returns the SHA-256 of the file that ends up as `main`.
fn make_zip(path: &Path, files: &[&str], main: &str) -> Result<String, String> {
    let mut z = zip::ZipWriter::new(std::fs::File::create(path).map_err(|e| e.to_string())?);
    let mut main_hash = None;
    for spec in files {
        let (src, name) = match spec.split_once('=') {
            Some((s, n)) => (s.to_string(), n.replace('\\', "/")),
            None => {
                let n = Path::new(spec).file_name().ok_or(format!("bad file {spec}"))?.to_string_lossy().to_string();
                (spec.to_string(), n)
            }
        };
        if !bgstore_core::manifest::safe_rel_path(&name) {
            return Err(format!("bad path in package: {name}"));
        }
        let data = std::fs::read(&src).map_err(|e| format!("{src}: {e}"))?;
        if name == main {
            main_hash = Some(sign::sha256_hex(&data));
        }
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .unix_permissions(0o755);
        z.start_file(name.as_str(), opts).map_err(|e| e.to_string())?;
        z.write_all(&data).map_err(|e| e.to_string())?;
    }
    z.finish().map_err(|e| e.to_string())?;
    main_hash.ok_or(format!("none of the files is the main file {main:?}; use --file SRC={main}"))
}

/// Today's date (UTC) as YYYY-MM-DD.
fn today() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let days = (secs / 86_400) as i64;
    // civil-from-days (Howard Hinnant's algorithm)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}")
}
