use std::path::{Component, Path, PathBuf};

/// Resolves `p` (relative to `ws`, or absolute) to a canonical path inside `ws`.
/// Refuses escapes, including via `..` and symlinks. The target may not exist yet
/// (its deepest existing ancestor must be inside the workspace).
pub fn resolve_in_workspace(ws: &Path, p: &str) -> Result<PathBuf, String> {
    let outside = || format!("path `{p}` is outside the workspace ({})", ws.display());
    let root = ws
        .canonicalize()
        .map_err(|e| format!("workspace {} is not accessible: {e}", ws.display()))?;
    let joined = if Path::new(p).is_absolute() {
        PathBuf::from(p)
    } else {
        root.join(p)
    };

    // Find the deepest ancestor that exists as a filesystem entry (dangling symlinks count).
    let mut existing = joined.as_path();
    let mut remainder: Vec<&std::ffi::OsStr> = Vec::new();
    while std::fs::symlink_metadata(existing).is_err() {
        match (existing.file_name(), existing.parent()) {
            (Some(name), Some(parent)) => {
                remainder.push(name);
                existing = parent;
            }
            _ => return Err(outside()),
        }
    }
    let mut resolved = existing.canonicalize().map_err(|_| outside())?;
    if !resolved.starts_with(&root) {
        return Err(outside());
    }
    // `file_name()` is None for a trailing `..`, so check the unresolved tail lexically too.
    let tail = joined.strip_prefix(existing).unwrap_or(Path::new(""));
    if tail.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(outside());
    }
    for name in remainder.into_iter().rev() {
        resolved.push(name);
    }
    Ok(resolved)
}
