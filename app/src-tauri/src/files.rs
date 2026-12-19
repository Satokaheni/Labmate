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

/// `search` with its limits given. The first walk may take `first` of time. Only if it finds
/// nothing does the second walk run, with its own `second`; it ignores the parent folders'
/// `.gitignore` files, so a parent ignore that hides the whole workspace cannot leave the picker
/// empty. `search` gives each walk half of the second.
pub fn search_limited(
    workspace: &Path,
    query: &str,
    entries: usize,
    first: Duration,
    second: Duration,
) -> Vec<String> {
    // Parent rules apply only inside a repo, as git's do: a repo's root ignores count from a
    // subfolder, and a folder outside any repo reads only its own `.gitignore`.
    let in_repo = workspace.ancestors().any(|p| p.join(".git").exists());
    let mut files = walk(workspace, entries, Instant::now() + first, in_repo);
    if files.is_empty() {
        files = walk(workspace, entries, Instant::now() + second, false);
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

/// Every file under `workspace` that the walk reaches within `entries` entries and `time`.
/// Each entry counts toward the limit, folders included.
fn walk(
    workspace: &Path,
    entries: usize,
    deadline: Instant,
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
        if seen >= entries || Instant::now() >= deadline {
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
mod tests {
    use super::*;
    use std::fs;
    use std::time::Duration;

    fn tree(files: &[&str]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for f in files {
            let p = dir.path().join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, "x").unwrap();
        }
        dir
    }

    #[test]
    fn a_file_name_match_ranks_above_a_path_only_match() {
        let dir = tree(&["parse/notes.txt", "deep/x/y/parse.rs"]);
        let hits = search(dir.path(), "parse");
        assert_eq!(hits, vec!["deep/x/y/parse.rs", "parse/notes.txt"]);
    }

    #[test]
    fn shorter_paths_rank_first_within_a_group() {
        let dir = tree(&["zz/main.rs", "main.rs", "a/b/main.rs"]);
        assert_eq!(
            search(dir.path(), "main"),
            vec!["main.rs", "zz/main.rs", "a/b/main.rs"]
        );
    }

    #[test]
    fn letters_match_in_order_ignoring_case() {
        let dir = tree(&["Src/Main.RS", "sumrain.txt", "other.md"]);
        let hits = search(dir.path(), "mr");
        assert!(hits.contains(&"Src/Main.RS".to_string()));
        assert!(!hits.contains(&"other.md".to_string()));
        assert!(
            hits.contains(&"sumrain.txt".to_string()),
            "m then r in order"
        );
        assert!(!search(dir.path(), "rm").contains(&"sumrain.txt".to_string()));
    }

    #[test]
    fn a_query_with_no_match_gives_nothing() {
        let dir = tree(&["a.txt", "b.txt"]);
        assert!(search(dir.path(), "zzz").is_empty());
    }

    #[test]
    fn an_empty_query_gives_the_most_recently_changed_files() {
        let dir = tree(&["old.txt", "new.txt"]);
        let old = dir.path().join("old.txt");
        let new = dir.path().join("new.txt");
        let t0 = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        fs::File::options()
            .write(true)
            .open(&old)
            .unwrap()
            .set_modified(t0)
            .unwrap();
        fs::File::options()
            .write(true)
            .open(&new)
            .unwrap()
            .set_modified(std::time::SystemTime::now())
            .unwrap();
        assert_eq!(search(dir.path(), ""), vec!["new.txt", "old.txt"]);
    }

    #[test]
    fn results_are_capped_at_twenty() {
        let names: Vec<String> = (0..30).map(|i| format!("f{i:02}.txt")).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let dir = tree(&refs);
        assert_eq!(search(dir.path(), "f").len(), MAX_RESULTS);
        assert_eq!(search(dir.path(), "").len(), MAX_RESULTS);
    }

    #[test]
    fn the_walk_stops_at_the_file_cap() {
        let names: Vec<String> = (0..10).map(|i| format!("g{i}.txt")).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let dir = tree(&refs);
        assert_eq!(
            search_limited(dir.path(), "g", 4, MAX_TIME, Duration::ZERO).len(),
            4
        );
    }

    #[test]
    fn hidden_and_ignored_files_are_skipped() {
        let dir = tree(&[".secret.txt", "visible.txt", "build/out.txt", ".gitignore"]);
        fs::write(dir.path().join(".gitignore"), "build/\n").unwrap();
        let all = search(dir.path(), "");
        assert_eq!(all, vec!["visible.txt"]);
    }

    #[test]
    fn symlinks_are_not_followed() {
        let dir = tree(&["real/inside.txt"]);
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(dir.path().join("real"), &link).unwrap();
        let hits = search(dir.path(), "inside");
        assert_eq!(hits, vec!["real/inside.txt"]);
    }

    #[test]
    fn a_gitignore_in_a_parent_folder_does_not_hide_the_workspace() {
        let root = tree(&["ws/a.txt"]);
        fs::write(root.path().join(".gitignore"), "*\n").unwrap();
        assert_eq!(search(&root.path().join("ws"), ""), vec!["a.txt"]);
    }

    #[test]
    fn the_cap_counts_every_entry_not_only_files() {
        // Ten folders, each with a file: four entries can hold at most two files.
        let names: Vec<String> = (0..10).map(|i| format!("d{i}/f.txt")).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let dir = tree(&refs);
        let got = search_limited(dir.path(), "", 4, MAX_TIME, Duration::ZERO);
        assert!(got.len() <= 2, "{got:?}");
    }

    #[test]
    fn the_walk_stops_when_its_time_is_up() {
        let dir = tree(&["a.txt", "b.txt", "c.txt"]);
        assert!(
            search_limited(dir.path(), "", MAX_ENTRIES, Duration::ZERO, Duration::ZERO).is_empty()
        );
        assert_eq!(
            search_limited(dir.path(), "", MAX_ENTRIES, MAX_TIME, Duration::ZERO).len(),
            3
        );
    }

    #[test]
    fn a_repo_root_ignore_applies_when_searching_from_a_subfolder() {
        let dir = tree(&[
            "app/src-tauri/src/main.rs",
            "app/src-tauri/target/debug/build.rs",
        ]);
        fs::write(dir.path().join(".gitignore"), "target/\n").unwrap();
        // The root's ignores count inside a repo, so the root is one.
        fs::create_dir(dir.path().join(".git")).unwrap();
        let sub = dir.path().join("app/src-tauri");
        assert_eq!(search(&sub, ""), vec!["src/main.rs"]);
    }

    #[test]
    fn a_parent_star_with_a_negation_still_lists_the_workspace() {
        // With and without the workspace's own .git: a parent `*` must not hide its files.
        for with_git in [false, true] {
            let root = tree(&["ws/.env.example", "ws/src/main.rs", "ws/README.md"]);
            fs::write(root.path().join(".gitignore"), "*\n").unwrap();
            fs::write(root.path().join("ws/.gitignore"), "!.env.example\n").unwrap();
            if with_git {
                fs::create_dir(root.path().join("ws/.git")).unwrap();
            }
            let hits = search(&root.path().join("ws"), "");
            assert!(
                hits.contains(&"src/main.rs".to_string()),
                "git {with_git}: {hits:?}"
            );
            assert!(
                hits.contains(&"README.md".to_string()),
                "git {with_git}: {hits:?}"
            );
        }
    }

    #[test]
    fn a_first_walk_given_no_time_leaves_the_second_to_find_the_files() {
        let dir = tree(&["a.txt", "b.txt"]);
        let hits = search_limited(dir.path(), "", MAX_ENTRIES, Duration::ZERO, MAX_TIME);
        assert_eq!(hits.len(), 2, "{hits:?}");
    }

    #[test]
    fn a_repo_root_target_rule_applies_whether_git_is_a_folder_or_a_file() {
        for git_is_file in [false, true] {
            let dir = tree(&[
                "app/src-tauri/src/main.rs",
                "app/src-tauri/target/debug/build.rs",
            ]);
            fs::write(dir.path().join(".gitignore"), "target/\n").unwrap();
            if git_is_file {
                fs::write(dir.path().join(".git"), "gitdir: /nowhere\n").unwrap();
            } else {
                fs::create_dir(dir.path().join(".git")).unwrap();
            }
            let hits = search(&dir.path().join("app/src-tauri"), "");
            assert_eq!(hits, vec!["src/main.rs"], "git as file: {git_is_file}");
        }
    }
}
