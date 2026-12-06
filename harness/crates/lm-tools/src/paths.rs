use std::path::{Component, MAIN_SEPARATOR, MAIN_SEPARATOR_STR, Path, PathBuf};

/// Resolves `p` (relative to `ws`, or absolute) to a canonical path inside `ws`.
/// Refuses escapes, including via `..` and symlinks. The target may not exist yet
/// (its deepest existing ancestor must be inside the workspace).
pub fn resolve_in_workspace(ws: &Path, p: &str) -> Result<PathBuf, String> {
    let outside = || format!("path `{p}` is outside the workspace ({})", ws.display());
    let root = ws
        .canonicalize()
        .map_err(|e| format!("workspace {} is not accessible: {e}", ws.display()))?;
    // Models write `/` everywhere. A canonical Windows path is verbatim (`\\?\C:\...`), where
    // `/` is not a separator, so it becomes the platform's before the join.
    let native = if MAIN_SEPARATOR == '/' {
        p.to_string()
    } else {
        p.replace('/', MAIN_SEPARATOR_STR)
    };
    let joined = if Path::new(&native).is_absolute() {
        PathBuf::from(&native)
    } else {
        root.join(&native)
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
