//! Path handling that never trusts names coming from the other side.

use std::path::{Path, PathBuf};

use crate::{Error, Result};

const REMOTE_SEPARATOR: char = '/';

/// Joins a remote directory and an entry name.
#[must_use]
pub fn join_remote(directory: &str, name: &str) -> String {
    if directory.is_empty() || directory.ends_with(REMOTE_SEPARATOR) {
        format!("{directory}{name}")
    } else {
        format!("{directory}{REMOTE_SEPARATOR}{name}")
    }
}

/// Returns the last component of a remote path.
#[must_use]
pub fn remote_name(path: &str) -> Option<&str> {
    path.trim_end_matches(REMOTE_SEPARATOR)
        .rsplit(REMOTE_SEPARATOR)
        .next()
        .filter(|name| !name.is_empty())
}

/// Returns the directory that contains a remote path. The root has none.
#[must_use]
pub fn remote_parent(path: &str) -> Option<String> {
    let trimmed = path.trim_end_matches(REMOTE_SEPARATOR);
    let (parent, _) = trimmed.rsplit_once(REMOTE_SEPARATOR)?;
    Some(if parent.is_empty() { "/" } else { parent }.to_owned())
}

/// Checks that a name is a single component on the server.
pub fn check_remote_name(name: &str) -> Result<()> {
    let invalid =
        name.is_empty() || name == "." || name == ".." || name.contains([REMOTE_SEPARATOR, '\0']);
    if invalid {
        return Err(Error::InvalidName(name.to_owned()));
    }
    Ok(())
}

/// Checks that a name is a single, representable component on this computer.
///
/// A hostile server can answer a directory listing with names such as
/// `../../.bashrc`. Every name received from a server goes through here before
/// it becomes a local path.
pub fn check_local_name(name: &str) -> Result<()> {
    check_remote_name(name)?;
    if cfg!(windows) && !is_valid_on_windows(name) {
        return Err(Error::InvalidName(name.to_owned()));
    }
    Ok(())
}

fn is_valid_on_windows(name: &str) -> bool {
    let has_forbidden = name
        .chars()
        .any(|c| c.is_control() || matches!(c, '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'));
    let stem = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end()
        .to_ascii_uppercase();
    let is_numbered_device = ["COM", "LPT"].iter().any(|device| {
        stem.strip_prefix(device).is_some_and(|rest| {
            let mut chars = rest.chars();
            matches!(chars.next(), Some('0'..='9' | '¹' | '²' | '³')) && chars.next().is_none()
        })
    });
    let is_device = is_numbered_device
        || matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        );
    !has_forbidden && !is_device && !name.ends_with(['.', ' '])
}

/// Joins a local directory and a name received from a server.
pub fn join_local(directory: &Path, name: &str) -> Result<PathBuf> {
    check_local_name(name)?;
    Ok(directory.join(name))
}

/// Replaces a leading `~` with the home directory.
#[must_use]
pub fn expand_home(path: &str) -> PathBuf {
    let rest = path
        .strip_prefix('~')
        .filter(|rest| rest.is_empty() || rest.starts_with(['/', '\\']));
    match (rest, std::env::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest.trim_start_matches(['/', '\\'])),
        _ => PathBuf::from(path),
    }
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn remote_parent_should_stop_at_the_root() {
        assert_eq!(remote_parent("/"), None);
    }

    #[test]
    fn remote_parent_of_a_top_level_directory_should_be_the_root() {
        assert_eq!(remote_parent("/var"), Some("/".to_owned()));
    }

    #[test]
    fn join_remote_should_not_duplicate_the_separator() {
        assert_eq!(join_remote("/", "etc"), "/etc");
    }

    #[test]
    fn remote_name_should_ignore_trailing_separators() {
        assert_eq!(remote_name("/var/www/"), Some("www"));
    }

    #[test]
    fn join_local_should_reject_traversal() {
        for name in ["..", ".", "", "../x", "a/b", "/etc/passwd", "a\0b"] {
            assert!(join_local(Path::new("base"), name).is_err(), "{name:?}");
        }
    }

    #[test]
    fn windows_rules_should_reject_devices_streams_and_separators() {
        for name in ["..\\x", "C:x", "a:stream", "nul", "COM1.txt", "a.", "b "] {
            assert!(!is_valid_on_windows(name), "{name:?}");
        }
    }

    #[test]
    fn windows_rules_should_accept_ordinary_names() {
        for name in ["app.js", ".env", "Console.log", "común ñ.txt", "COM10"] {
            assert!(is_valid_on_windows(name), "{name:?}");
        }
    }

    #[test]
    fn expand_home_should_only_touch_a_leading_tilde() {
        assert_eq!(expand_home("/a/~b"), PathBuf::from("/a/~b"));
        assert_eq!(expand_home("~/x"), std::env::home_dir().unwrap().join("x"));
    }
}
