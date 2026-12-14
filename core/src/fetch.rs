//! Reading catalogs, manifests and packages from HTTPS URLs or (for testing) local files.

use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;

const USER_AGENT: &str = concat!("bgstore/", env!("CARGO_PKG_VERSION"));

fn is_url(s: &str) -> bool {
    s.starts_with("http://") || s.starts_with("https://")
}

fn local_path(s: &str) -> &str {
    s.strip_prefix("file://").unwrap_or(s)
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(20))
        .timeout_read(Duration::from_secs(60))
        .redirects(8) // GitHub release downloads redirect to its file storage
        .user_agent(USER_AGENT)
        .build()
}

fn describe(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(404, _) => "not found (404)".into(),
        ureq::Error::Status(code, r) => format!("HTTP {code} {}", r.status_text()),
        ureq::Error::Transport(t) => t.to_string(),
    }
}

/// Read a small file (catalog, manifest, signature) completely; at most 4 MB.
pub fn get_bytes(src: &str) -> Result<Vec<u8>, String> {
    if !is_url(src) {
        return std::fs::read(local_path(src)).map_err(|e| format!("{src}: {e}"));
    }
    let r = agent().get(src).call().map_err(describe)?;
    let mut v = Vec::new();
    r.into_reader().take(4 << 20).read_to_end(&mut v).map_err(|e| e.to_string())?;
    Ok(v)
}

/// Download `src` into `dest` while checking its size and SHA-256.
/// `progress(done, total)` is called as data arrives. On any error `dest` is removed.
pub fn download(
    src: &str,
    dest: &Path,
    size: u64,
    sha256: &str,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<(), String> {
    let r = download_inner(src, dest, size, sha256, progress);
    if r.is_err() {
        let _ = std::fs::remove_file(dest);
    }
    r
}

fn download_inner(
    src: &str,
    dest: &Path,
    size: u64,
    sha256: &str,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<(), String> {
    let mut reader: Box<dyn Read> = if is_url(src) {
        Box::new(agent().get(src).call().map_err(describe)?.into_reader())
    } else {
        Box::new(std::fs::File::open(local_path(src)).map_err(|e| format!("{src}: {e}"))?)
    };
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let mut out = std::fs::File::create(dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut done = 0u64;
    loop {
        let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        done += n as u64;
        if done > size {
            return Err("the download is bigger than the release says".into());
        }
        hasher.update(&buf[..n]);
        out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        progress(done, size);
    }
    out.sync_all().map_err(|e| e.to_string())?;
    if done != size {
        return Err(format!("download incomplete ({done} of {size} bytes)"));
    }
    let got = crate::sign::to_hex(&hasher.finalize());
    if !got.eq_ignore_ascii_case(sha256) {
        return Err("the download is damaged (SHA-256 does not match)".into());
    }
    Ok(())
}
