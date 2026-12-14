//! Dotted version numbers ("0.2.1", "6.8", firmware strings like "U743.6.8.2056").

use std::cmp::Ordering;
use std::fmt;

/// A version made of numbers separated by dots. Missing parts count as 0, so "6.8" == "6.8.0".
#[derive(Clone, Debug, Default, Eq)]
pub struct Version(pub Vec<u32>);

impl Version {
    /// Parse "1.2.3" (a leading "v" is allowed; anything after "-" or "+" is ignored).
    pub fn parse(s: &str) -> Option<Version> {
        let s = s.trim();
        let s = s.strip_prefix(['v', 'V']).unwrap_or(s);
        let core = s.split(['-', '+']).next()?;
        let parts: Option<Vec<u32>> = core.split('.').map(|p| p.parse().ok()).collect();
        let parts = parts?;
        if parts.is_empty() {
            None
        } else {
            Some(Version(parts))
        }
    }

    /// Pull a firmware version out of what `GetSoftwareVersion()` returns. The string starts
    /// with a model code and then the version, e.g. "U743.6.8.2056" or "PB632.6.5.1024":
    /// the first two consecutive numeric fields are taken as major.minor, plus the build if any.
    pub fn from_firmware(s: &str) -> Option<Version> {
        let parts: Vec<&str> = s.trim().split('.').collect();
        let num = |p: &str| -> Option<u32> {
            if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) {
                p.parse().ok()
            } else {
                None
            }
        };
        for i in 0..parts.len().saturating_sub(1) {
            if let (Some(a), Some(b)) = (num(parts[i]), num(parts[i + 1])) {
                let mut v = vec![a, b];
                if let Some(c) = parts.get(i + 2).and_then(|p| num(p)) {
                    v.push(c);
                }
                return Some(Version(v));
            }
        }
        None
    }

    fn part(&self, i: usize) -> u32 {
        self.0.get(i).copied().unwrap_or(0)
    }
}

impl PartialEq for Version {
    fn eq(&self, o: &Self) -> bool {
        self.cmp(o) == Ordering::Equal
    }
}

impl Ord for Version {
    fn cmp(&self, o: &Self) -> Ordering {
        let n = self.0.len().max(o.0.len());
        (0..n).map(|i| self.part(i).cmp(&o.part(i))).find(|c| c.is_ne()).unwrap_or(Ordering::Equal)
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s: Vec<String> = self.0.iter().map(|n| n.to_string()).collect();
        f.write_str(&s.join("."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn compares() {
        assert!(v("0.10.0") > v("0.9.9"));
        assert_eq!(v("6.8"), v("6.8.0"));
        assert!(v("v1.2") < v("1.2.1"));
        assert_eq!(v("1.0.0-beta"), v("1.0.0"));
        assert!(Version::parse("abc").is_none());
    }

    #[test]
    fn firmware_strings() {
        assert_eq!(Version::from_firmware("U743.6.8.2056"), Some(v("6.8.2056")));
        assert_eq!(Version::from_firmware("PB632.6.5.1024"), Some(v("6.5.1024")));
        assert_eq!(Version::from_firmware("5.19"), Some(v("5.19")));
        assert_eq!(Version::from_firmware("unknown"), None);
    }
}
