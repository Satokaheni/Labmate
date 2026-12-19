//! The `@`-file picker's search: the files of a workspace that a query's letters match, best
//! first. Walks the folder with `ignore`, so the workspace's own `.gitignore` is respected, and
//! hidden files are skipped. Symlinks are not followed. Inside a git repo, the `.gitignore` files
//! of the folders above the workspace apply too, as git's do. If the first walk finds nothing,
//! a second walk reads the workspace's own `.gitignore` only, so a parent ignore that hides the
//! whole workspace cannot leave the picker empty.

use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use ignore::WalkBuilder;

/// The most entries (files and folders) one search reads before it stops.
pub const MAX_ENTRIES: usize = 20_000;

/// The longest one search may walk before it stops with what it has.
pub const MAX_TIME: Duration = Duration::from_secs(1);

/// The most results one search returns.
pub const MAX_RESULTS: usize = 20;

/// Relative paths, `/`-separated, best match first. An empty query gives the most recently
/// changed files.
pub fn search(workspace: &Path, query: &str) -> Vec<String> {
    search_limited(workspace, query, MAX_ENTRIES, MAX_TIME / 2, MAX_TIME / 2)
}

/// `search` with its limits given: both walks end `first + second` after the start. The first
/// walk gives up after `first` only while it has found nothing; one that is finding files keeps
/// going. Then the second walk runs with the rest of the time; it ignores the parent folders'
/// `.gitignore` files, so a parent ignore that hides the whole workspace cannot leave the picker
/// empty. `search` gives `first` and `second` half of the second each.
///
/// If the workspace has no `.git` of its own and a `!` rule brings back some files, only those
/// are shown, as in git: the first walk found something, so the second doesn't run.
pub fn search_limited(
    workspace: &Path,
    query: &str,
    entries: usize,
    first: Duration,
    second: Duration,
) -> Vec<String> {
    // Parent rules apply only inside a repo, as git's do: a repo's root ignores count from a
    // subfolder, and a folder outside any repo reads only its own `.gitignore`. The `ignore`
    // crate resolves symlinks before it looks upward, so this check must too.
    let real = workspace.canonicalize();
    let real = real.as_deref().unwrap_or(workspace);
    let in_repo = real.ancestors().any(|p| p.join(".git").exists());
    let start = Instant::now();
    let [(give_up, total), (again, _)] = walk_times(first, second);
    let mut files = walk(workspace, entries, start, give_up, total, in_repo);
    if files.is_empty() {
        files = walk(workspace, entries, start, again, total, false);
    }
    if query.trim().is_empty() {
        let mut dated: Vec<(SystemTime, String)> = files;
        dated.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        return dated
            .into_iter()
            .take(MAX_RESULTS)
            .map(|(_, path)| path)
            .collect();
    }
    let q: Vec<char> = query
        .to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let mut hits: Vec<(bool, String)> = files
        .into_iter()
        .filter_map(|(_, path)| {
            let name = path.rsplit('/').next().unwrap_or(&path).to_string();
            if !in_order(&q, &path) {
                return None;
            }
            Some((!in_order(&q, &name), path))
        })
        .collect();
    // File-name matches first, then shorter paths, then alphabetical.
    hits.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.len().cmp(&b.1.len()))
            .then_with(|| a.1.cmp(&b.1))
    });
    hits.into_iter()
        .take(MAX_RESULTS)
        .map(|(_, path)| path)
        .collect()
}

/// Whether the query's letters appear in `text` in order, ignoring case.
fn in_order(query: &[char], text: &str) -> bool {
    let mut want = query.iter();
    let mut next = want.next();
    for c in text.to_lowercase().chars() {
        match next {
            Some(q) if *q == c => next = want.next(),
            None => break,
            _ => {}
        }
    }
    next.is_none()
}

/// The `(give_up, total)` times of the two walks. Both count from one start: the first may give
/// up after `first` if it has found nothing, and both end `first + second` after the start.
fn walk_times(first: Duration, second: Duration) -> [(Duration, Duration); 2] {
    let total = first + second;
    [(first, total), (total, total)]
}

/// Whether a walk stops now. Past `give_up` it stops only while it has found nothing; past
/// `total` it always stops.
fn time_is_up(elapsed: Duration, found_any: bool, give_up: Duration, total: Duration) -> bool {
    elapsed >= total || (elapsed >= give_up && !found_any)
}

/// Every file under `workspace` that the walk reaches within `entries` entries and the time
/// (see `time_is_up`), counted from `start`. Each entry counts toward the limit, folders included.
fn walk(
    workspace: &Path,
    entries: usize,
    start: Instant,
    give_up: Duration,
    total: Duration,
    repo_rules: bool,
) -> Vec<(SystemTime, String)> {
    let mut out = Vec::new();
    let walker = WalkBuilder::new(workspace)
        .follow_links(false)
        // The workspace's own .gitignore applies even outside a git repo. Git's rules for
        // folders above it (the repo's root ignores) apply only when it is inside a repo.
        .require_git(repo_rules)
        .parents(repo_rules)
        .build();
    for (seen, entry) in walker.flatten().filter(|e| e.depth() > 0).enumerate() {
        if seen >= entries || time_is_up(start.elapsed(), !out.is_empty(), give_up, total) {
            break;
        }
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let Ok(rel) = entry.path().strip_prefix(workspace) else {
            continue;
        };
        let parts: Vec<String> = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        let modified = entry
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .unwrap_or(SystemTime::UNIX_EPOCH);
        out.push((modified, parts.join("/")));
    }
    out
}

#[cfg(test)]
#[path = "files_tests.rs"]
mod tests;
