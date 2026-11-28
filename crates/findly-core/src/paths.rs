//! Path handling: app data directory resolution and safe validation of user-supplied paths.

use crate::error::{FindlyError, Result};
use std::path::{Component, Path, PathBuf};

/// Resolve the application data directory.
/// Priority: `FINDLY_DATA_DIR` env var → platform data dir (supplied by the host app) → `./.findly`.
pub fn data_dir(platform_default: Option<PathBuf>) -> PathBuf {
    if let Ok(p) = std::env::var("FINDLY_DATA_DIR") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    platform_default.unwrap_or_else(|| PathBuf::from(".findly"))
}

/// Validate and canonicalise a folder chosen by the user.
pub fn canonical_folder(input: &str) -> Result<PathBuf> {
    let p = validate_raw(input)?;
    let canon = dunce_canonicalize(&p)?;
    if !canon.is_dir() {
        return Err(FindlyError::InvalidPath("not a directory".into()));
    }
    if is_filesystem_root(&canon) {
        return Err(FindlyError::InvalidPath(
            "Indexing an entire drive is not allowed. Choose specific folders instead.".into(),
        ));
    }
    Ok(canon)
}

fn validate_raw(input: &str) -> Result<PathBuf> {
    if input.is_empty() || input.len() > 4096 || input.contains('\0') {
        return Err(FindlyError::InvalidPath(
            "empty, too long or contains NUL".into(),
        ));
    }
    let p = PathBuf::from(input);
    if !p.is_absolute() {
        return Err(FindlyError::InvalidPath("path must be absolute".into()));
    }
    Ok(p)
}

/// Canonicalise without Windows `\\?\` verbatim prefixes so paths stay user-readable
/// and comparable with paths produced by directory walking.
pub fn dunce_canonicalize(p: &Path) -> Result<PathBuf> {
    let c = std::fs::canonicalize(p)?;
    #[cfg(windows)]
    {
        let s = c.to_string_lossy();
        if let Some(rest) = s.strip_prefix(r"\\?\") {
            if !rest.starts_with("UNC\\") {
                return Ok(PathBuf::from(rest));
            }
        }
    }
    Ok(c)
}

fn is_filesystem_root(p: &Path) -> bool {
    p.parent().is_none()
}

/// Return true if `child` is lexically inside `root` (both canonical). Rejects `..` components.
pub fn is_within(root: &Path, child: &Path) -> bool {
    if child
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return false;
    }
    child.starts_with(root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_relative_and_nul() {
        assert!(canonical_folder("relative/dir").is_err());
        assert!(canonical_folder("/tmp/\0evil").is_err());
        assert!(canonical_folder("").is_err());
    }

    #[test]
    fn rejects_root() {
        #[cfg(unix)]
        assert!(canonical_folder("/").is_err());
    }

    #[test]
    fn traversal_is_resolved_or_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("a");
        std::fs::create_dir(&sub).unwrap();
        let tricky = format!("{}/a/../a", dir.path().display());
        let c = canonical_folder(&tricky).unwrap();
        assert_eq!(c, dunce_canonicalize(&sub).unwrap());
        let root = dunce_canonicalize(dir.path()).unwrap();
        assert!(is_within(&root, &c));
        assert!(!is_within(&c, &root));
        assert!(!is_within(&root, &root.join("a/../../etc")));
    }
}
