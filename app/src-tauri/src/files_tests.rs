//! The file search tests.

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
    // The repo is the parent, so its `*` applies to the first walk, which finds nothing, and the
    // second walk has to run. A `.git` in `ws` itself would stop the parent rules at `ws`.
    fs::create_dir(root.path().join(".git")).unwrap();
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
    assert!(search_limited(dir.path(), "", MAX_ENTRIES, Duration::ZERO, Duration::ZERO).is_empty());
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
    fs::create_dir(dir.path().join(".git")).unwrap();
    let hits = search_limited(dir.path(), "", MAX_ENTRIES, Duration::ZERO, MAX_TIME);
    assert_eq!(hits.len(), 2, "{hits:?}");
}

#[test]
fn a_walk_that_found_files_may_use_its_whole_time() {
    let (half, total) = (Duration::from_millis(500), Duration::from_secs(1));
    let ms = Duration::from_millis;
    assert!(!time_is_up(ms(100), false, half, total));
    assert!(time_is_up(ms(600), false, half, total), "nothing found");
    assert!(!time_is_up(ms(600), true, half, total), "found files");
    assert!(time_is_up(ms(1000), true, half, total));
    assert!(time_is_up(ms(1000), false, total, total));
}

#[test]
fn a_workspace_reached_through_a_symlink_still_gets_the_repo_rules() {
    let dir = tree(&["sub/src/main.rs", "sub/target/o.rs"]);
    fs::write(dir.path().join(".gitignore"), "target/\n").unwrap();
    fs::create_dir(dir.path().join(".git")).unwrap();
    let outside = tempfile::tempdir().unwrap();
    let link = outside.path().join("link");
    std::os::unix::fs::symlink(dir.path().join("sub"), &link).unwrap();
    assert_eq!(search(&link, ""), vec!["src/main.rs"]);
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

#[test]
fn the_two_walks_share_one_total_time() {
    let (first, second) = (Duration::from_millis(300), Duration::from_millis(700));
    let total = first + second;
    assert_eq!(walk_times(first, second), [(first, total), (total, total)]);
    let none = Duration::ZERO;
    assert_eq!(walk_times(none, second), [(none, second), (second, second)]);
}
