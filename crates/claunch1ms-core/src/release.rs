//! Comparing versions, for the "check for updates" button.

/// The page new versions are published on.
pub const PAGE: &str = "https://github.com/Ray7Hwang/claunch1ms/releases/latest";

/// A version number, `1.2.3`, with or without a leading `v`. A suffix
/// (`-beta.1`) marks a version before the plain one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    numbers: [u32; 3],
    /// Sorts a finished version after its previews.
    finished: bool,
}

impl Version {
    pub fn parse(text: &str) -> Option<Version> {
        let text = text.trim().trim_start_matches(['v', 'V']);
        let (numbers, finished) = match text.split_once('-') {
            Some((numbers, _)) => (numbers, false),
            None => (text, true),
        };
        let mut out = [0; 3];
        let mut parts = numbers.split('.');
        for (slot, part) in out.iter_mut().zip(&mut parts) {
            *slot = part.parse().ok()?;
        }
        parts.next().is_none().then_some(Version { numbers: out, finished })
    }
}

/// The version a release page's address names: GitHub answers the address of
/// the latest release with `…/releases/tag/v1.2.3`.
pub fn version_in(address: &str) -> Option<&str> {
    let (_, tag) = address.rsplit_once("/releases/tag/")?;
    let tag = tag.split(['?', '#', '/']).next()?;
    Version::parse(tag).map(|_| tag.trim_start_matches(['v', 'V']))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare() {
        let v = |s| Version::parse(s).unwrap();
        assert!(v("v1.10.0") > v("1.9.9"));
        assert!(v("1.0") == v("1.0.0") && v("1.0.0-beta.2") < v("1.0.0"));
        for bad in ["", "v", "1.x", "1.2.3.4"] {
            assert_eq!(Version::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_version_is_in_the_address() {
        assert_eq!(version_in("https://github.com/a/b/releases/tag/v1.2.3"), Some("1.2.3"));
        assert_eq!(version_in("https://github.com/a/b/releases"), None);
    }
}
