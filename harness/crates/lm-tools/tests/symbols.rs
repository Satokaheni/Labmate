use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use lm_tools::symbols::{Symbol, SymbolIndex, SymbolKind};
use lm_tools::{Registry, ToolCtx, ToolOutput};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/symbols")
}

fn fixture_index() -> SymbolIndex {
    SymbolIndex::build(&fixtures())
}

fn names(syms: &[&Symbol]) -> Vec<String> {
    syms.iter().map(|s| s.name.clone()).collect()
}

fn one<'a>(idx: &'a SymbolIndex, name: &str) -> &'a Symbol {
    let found: Vec<&Symbol> = idx
        .find(name, None)
        .into_iter()
        .filter(|s| s.name == name)
        .collect();
    assert_eq!(found.len(), 1, "expected exactly one {name}: {found:?}");
    found[0]
}

#[test]
fn rust_impl_methods_are_qualified_by_type() {
    let idx = fixture_index();
    let found: Vec<&Symbol> = idx
        .find("Game::seat_copy", None)
        .into_iter()
        .filter(|s| s.path == "rust_game.rs")
        .collect();
    assert_eq!(found.len(), 1);
    let s = found[0];
    assert_eq!(s.name, "Game::seat_copy");
    assert_eq!(s.kind, SymbolKind::Method);
    assert_eq!((s.start_line, s.end_line), (10, 13));
    assert!(
        s.signature.starts_with("pub fn seat_copy"),
        "{}",
        s.signature
    );
    assert_eq!(one(&idx, "free_helper").kind, SymbolKind::Function);
    assert_eq!(one(&idx, "Game").kind, SymbolKind::Struct);
}

#[test]
fn rust_trait_impl_and_module_items() {
    let idx = fixture_index();
    assert_eq!(one(&idx, "Shape").kind, SymbolKind::Trait);
    assert_eq!(one(&idx, "Shape::area").kind, SymbolKind::Method);
    // the impl's method is qualified by the type, not the trait
    let impl_area: Vec<&Symbol> = idx
        .find("Circle::area", None)
        .into_iter()
        .filter(|s| s.name == "Circle::area")
        .collect();
    assert_eq!(impl_area.len(), 1);
    assert_eq!(impl_area[0].kind, SymbolKind::Method);
    assert_eq!(one(&idx, "Color").kind, SymbolKind::Enum);
    assert_eq!(one(&idx, "LIMIT").kind, SymbolKind::Const);
    assert_eq!(one(&idx, "Id").kind, SymbolKind::Type);
    assert_eq!(one(&idx, "inner").kind, SymbolKind::Module);
    assert_eq!(one(&idx, "inner::deep").kind, SymbolKind::Function);
    assert_eq!(one(&idx, "inner::Thing").kind, SymbolKind::Struct);
}

#[test]
fn python_methods_are_qualified_by_class() {
    let idx = fixture_index();
    assert_eq!(one(&idx, "top_level").kind, SymbolKind::Function);
    assert_eq!(one(&idx, "Greeter").kind, SymbolKind::Class);
    let hello = one(&idx, "Greeter.hello");
    assert_eq!(hello.kind, SymbolKind::Method);
    assert_eq!(hello.path, "py_sample.py");
    assert_eq!((hello.start_line, hello.end_line), (6, 7));
    assert_eq!(hello.signature, "def hello(self):");
    assert_eq!(one(&idx, "Greeter.bye").kind, SymbolKind::Method);
}

#[test]
fn csharp_and_typescript_members_are_found() {
    let idx = fixture_index();
    assert_eq!(one(&idx, "IRunner").kind, SymbolKind::Interface);
    assert_eq!(one(&idx, "Worker").kind, SymbolKind::Class);
    assert_eq!(one(&idx, "Worker.Work").kind, SymbolKind::Method);
    assert_eq!(one(&idx, "Mode").kind, SymbolKind::Enum);
    assert_eq!(one(&idx, "Point").kind, SymbolKind::Struct);

    assert_eq!(one(&idx, "Options").kind, SymbolKind::Interface);
    assert_eq!(one(&idx, "Service").kind, SymbolKind::Class);
    assert_eq!(one(&idx, "Service.start").kind, SymbolKind::Method);
    let helper = one(&idx, "helper");
    assert_eq!(helper.kind, SymbolKind::Function);
    assert!(helper.signature.starts_with("export function helper"));
    assert_eq!(one(&idx, "Alias").kind, SymbolKind::Type);
    assert_eq!(one(&idx, "Level").kind, SymbolKind::Enum);

    assert_eq!(one(&idx, "Widget").kind, SymbolKind::Function);
    assert_eq!(one(&idx, "Panel.render").kind, SymbolKind::Method);
}

#[test]
fn find_prefers_exact_then_last_segment_then_substring() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("a.rs"),
        "pub struct Game;\nimpl Game {\n    pub fn seat_copy(&self) {}\n}\n\
         pub fn seat_copy() {}\npub fn my_seat_copy_all() {}\n",
    )
    .unwrap();
    fs::write(
        dir.path().join("b.rs"),
        "pub struct Other;\nimpl Other {\n    pub fn seat_copy(&self) {}\n}\n",
    )
    .unwrap();
    let idx = SymbolIndex::build(dir.path());

    // exact qualified name wins over everything else
    assert_eq!(
        names(&idx.find("Game::seat_copy", None)),
        ["Game::seat_copy"]
    );
    // an exact match on an unqualified name beats last-segment matches
    assert_eq!(names(&idx.find("seat_copy", None)), ["seat_copy"]);
    // last segment, sorted by path then line
    let by_segment = idx.find("Game", Some(SymbolKind::Struct));
    assert_eq!(names(&by_segment), ["Game"]);
    // no exact match: last segment equals the query
    let dir2 = tempfile::tempdir().unwrap();
    fs::write(
        dir2.path().join("a.rs"),
        "pub struct A;\nimpl A {\n    pub fn run(&self) {}\n}\npub struct B;\nimpl B {\n    pub fn run(&self) {}\n}\npub fn run_fast() {}\n",
    )
    .unwrap();
    let idx2 = SymbolIndex::build(dir2.path());
    assert_eq!(names(&idx2.find("run", None)), ["A::run", "B::run"]);
    // substring, case-insensitive, only when nothing matched more tightly
    assert_eq!(names(&idx2.find("FAST", None)), ["run_fast"]);
    // kind filter
    // the kind filter applies before the tiers, so only the substring tier is left for functions
    assert_eq!(
        names(&idx2.find("run", Some(SymbolKind::Function))),
        ["run_fast"]
    );
    assert_eq!(idx2.find("run", Some(SymbolKind::Method)).len(), 2);
    assert!(idx2.find("nothing_like_this", None).is_empty());
}

#[test]
fn index_ignores_target_and_gitignored_dirs() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join(".gitignore"), "generated/\n").unwrap();
    for sub in ["src", "generated", "target/debug", "node_modules/pkg"] {
        fs::create_dir_all(root.join(sub)).unwrap();
    }
    fs::write(root.join("src/lib.rs"), "pub fn kept() {}\n").unwrap();
    fs::write(root.join("generated/g.rs"), "pub fn from_ignored() {}\n").unwrap();
    fs::write(root.join("target/debug/t.rs"), "pub fn from_target() {}\n").unwrap();
    fs::write(
        root.join("node_modules/pkg/i.ts"),
        "export function from_modules() {}\n",
    )
    .unwrap();
    let idx = SymbolIndex::build(root);
    assert_eq!(names(&idx.find("kept", None)), ["kept"]);
    assert_eq!(idx.find("kept", None)[0].path, "src/lib.rs");
    for gone in ["from_ignored", "from_target", "from_modules"] {
        assert!(idx.find(gone, None).is_empty(), "{gone} should be skipped");
    }
}

#[test]
fn index_survives_broken_and_binary_files() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::copy(fixtures().join("broken.rs"), root.join("broken.rs")).unwrap();
    fs::write(root.join("binary.rs"), [0u8, 159, 146, 150, 0, 255, 254]).unwrap();
    fs::write(root.join("latin1.py"), b"def caf\xe9():\n    pass\n").unwrap();
    let mut big = String::from("pub fn tiny() {}\n");
    big.push_str(&"// padding\n".repeat(100_000));
    big.push_str("pub fn huge_file_fn() {}\n");
    assert!(big.len() > 1024 * 1024);
    fs::write(root.join("big.rs"), big).unwrap();
    fs::write(root.join("ok.py"), "def fine():\n    pass\n").unwrap();

    let idx = SymbolIndex::build(root);
    assert_eq!(names(&idx.find("fine", None)), ["fine"]);
    // the broken file still yields what the tree could recover
    assert_eq!(names(&idx.find("fine_before", None)), ["fine_before"]);
    assert!(
        idx.find("tiny", None).is_empty(),
        "files over 1 MB are skipped"
    );
    assert!(idx.find("huge_file_fn", None).is_empty());
    assert!(
        idx.find("caf", None).is_empty(),
        "non-UTF-8 files are skipped"
    );
}

#[test]
fn refresh_picks_up_an_edited_file() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("a.rs"), "pub fn old_name() {}\n").unwrap();
    fs::write(root.join("gone.rs"), "pub fn doomed() {}\n").unwrap();
    let mut idx = SymbolIndex::build(root);
    assert_eq!(names(&idx.find("old_name", None)), ["old_name"]);
    assert_eq!(names(&idx.find("doomed", None)), ["doomed"]);

    fs::write(root.join("a.rs"), "pub fn new_name() {}\n").unwrap();
    let later = SystemTime::now() + Duration::from_secs(10);
    fs::OpenOptions::new()
        .write(true)
        .open(root.join("a.rs"))
        .unwrap()
        .set_modified(later)
        .unwrap();
    fs::remove_file(root.join("gone.rs")).unwrap();
    fs::write(root.join("fresh.py"), "def added():\n    pass\n").unwrap();
    idx.refresh(root);

    assert!(idx.find("old_name", None).is_empty());
    assert_eq!(names(&idx.find("new_name", None)), ["new_name"]);
    assert!(idx.find("doomed", None).is_empty());
    assert_eq!(names(&idx.find("added", None)), ["added"]);
}

#[test]
#[ignore = "needs the private e1 copy under $LABMATE_BENCH_DIR; never runs in CI"]
fn index_builds_on_the_e1_engine_quickly() {
    let Ok(bench) = std::env::var("LABMATE_BENCH_DIR") else {
        return;
    };
    let engine = Path::new(&bench).join("e1-base/engine");
    if !engine.is_dir() {
        return;
    }
    let start = Instant::now();
    let idx = SymbolIndex::build(&engine);
    let took = start.elapsed();
    eprintln!("indexed {} in {took:?}", engine.display());
    assert!(took < Duration::from_secs(5), "took {took:?}");
    assert!(
        !idx.find("Game::seat_copy", None).is_empty(),
        "Game::seat_copy not found"
    );
}

fn index_of(file: &str, src: &str) -> (tempfile::TempDir, SymbolIndex) {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(file), src).unwrap();
    let idx = SymbolIndex::build(dir.path());
    (dir, idx)
}

#[test]
fn a_deeply_nested_expression_keeps_the_symbols_above_it() {
    // 50,000 nested lists: deeper than any real code, and too deep to walk by recursion.
    let depth = 50_000;
    let src = format!(
        "def before():\n    pass\n\nx = {}1{}\n\ndef after():\n    pass\n",
        "[".repeat(depth),
        "]".repeat(depth)
    );
    let (_d, idx) = index_of("deep.py", &src);
    assert_eq!(names(&idx.find("before", None)), ["before"]);
    assert_eq!(names(&idx.find("after", None)), ["after"]);
}

#[test]
fn csharp_attribute_is_not_the_signature() {
    let (_d, idx) = index_of(
        "t.cs",
        "public class T\n{\n    [Fact]\n    public void X()\n    {\n    }\n}\n",
    );
    let s = one(&idx, "T.X");
    assert_eq!(s.signature, "public void X()");
    assert_eq!((s.start_line, s.end_line), (3, 6));
}

#[test]
fn typescript_decorator_is_not_the_signature() {
    let (_d, idx) = index_of(
        "t.ts",
        "export class C {\n    @Input({\n        a: 1,\n    })\n    foo(): void {}\n}\n",
    );
    let s = one(&idx, "C.foo");
    assert_eq!(s.signature, "foo(): void {}");
    assert_eq!((s.start_line, s.end_line), (2, 5));
}

#[test]
fn python_span_includes_decorators() {
    let (_d, idx) = index_of(
        "t.py",
        "class K:\n    @staticmethod\n    def f():\n        pass\n",
    );
    let s = one(&idx, "K.f");
    assert_eq!(s.signature, "def f():");
    assert_eq!((s.start_line, s.end_line), (2, 4));
}

#[test]
fn rust_span_includes_doc_comments_and_attributes() {
    let (_d, idx) = index_of(
        "t.rs",
        "// unrelated\n\n/// First doc line.\n/// Second.\n#[inline]\npub fn documented() {}\n",
    );
    let s = one(&idx, "documented");
    assert_eq!(s.signature, "pub fn documented() {}");
    assert_eq!((s.start_line, s.end_line), (3, 6));
}

#[test]
fn arrow_and_function_expression_bodies_are_opaque() {
    let (_d, idx) = index_of(
        "t.ts",
        "export const App = () => {\n    function handle() {}\n    const o = { render() {} };\n};\n\
         const g = function () { function inner() {} };\nexport function real() {}\n",
    );
    for hidden in ["handle", "render", "inner"] {
        assert!(idx.find(hidden, None).is_empty(), "{hidden} leaked");
    }
    assert_eq!(names(&idx.find("real", None)), ["real"]);
}

#[test]
fn empty_or_blank_query_finds_nothing() {
    let idx = fixture_index();
    assert!(idx.find("", None).is_empty());
    assert!(idx.find("   ", None).is_empty());
}

#[test]
fn dot_and_double_colon_are_the_same_separator() {
    let idx = fixture_index();
    assert_eq!(
        names(&idx.find("Game.seat_copy", None)),
        ["Game::seat_copy"]
    );
    assert_eq!(names(&idx.find("Greeter::hello", None)), ["Greeter.hello"]);
    assert_eq!(
        names(&idx.find("Game::seat_copy", None)),
        ["Game::seat_copy"]
    );
}

#[test]
fn symbol_kind_parse_inverts_as_str() {
    for k in [
        SymbolKind::Function,
        SymbolKind::Method,
        SymbolKind::Struct,
        SymbolKind::Enum,
        SymbolKind::Trait,
        SymbolKind::Class,
        SymbolKind::Interface,
        SymbolKind::Const,
        SymbolKind::Type,
        SymbolKind::Module,
    ] {
        assert_eq!(SymbolKind::parse(k.as_str()), Some(k));
    }
    assert_eq!(SymbolKind::parse("nope"), None);
}

fn tool_ctx(ws: &Path) -> ToolCtx {
    ToolCtx {
        workspace: ws.to_path_buf(),
        cancel: CancellationToken::new(),
        max_output_chars: 100_000,
        shell_timeout: Duration::from_secs(5),
        searxng_url: String::new(),
        search_interval: Duration::ZERO,
        search_retry_wait: Duration::ZERO,
    }
}

async fn run(name: &str, args: Value, ctx: &ToolCtx) -> ToolOutput {
    let reg = Registry::standard(&[name.to_string()]);
    reg.get(name).unwrap().call(args, ctx).await
}

#[tokio::test]
async fn find_symbol_lists_matches_with_locations() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("a.rs"),
        "pub struct Game;\nimpl Game {\n    pub fn seat_copy(&self) {}\n}\n",
    )
    .unwrap();
    let c = tool_ctx(dir.path());
    let out = run("find_symbol", json!({"name": "seat_copy"}), &c).await;
    assert!(!out.is_error, "{}", out.content);
    assert_eq!(
        out.content,
        "a.rs:3-3  method  Game::seat_copy  pub fn seat_copy(&self) {}"
    );
    let none = run("find_symbol", json!({"name": "zzz_missing"}), &c).await;
    assert!(!none.is_error);
    assert_eq!(none.content, "no symbol matches zzz_missing");
    let blank = run("find_symbol", json!({"name": ""}), &c).await;
    assert_eq!(blank.content, "no symbol matches ");
    let bad = run("find_symbol", json!({"name": "x", "kind": "widget"}), &c).await;
    assert!(bad.is_error);
    assert!(
        bad.content.contains("widget") && bad.content.contains("function, method, struct"),
        "{}",
        bad.content
    );
    let by_kind = run("find_symbol", json!({"name": "Game", "kind": "struct"}), &c).await;
    assert_eq!(by_kind.content, "a.rs:1-1  struct  Game  pub struct Game;");
}

#[tokio::test]
async fn find_symbol_notes_looser_matches_after_an_exact_one() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("a.rs"),
        "pub fn run() {}\npub fn run_fast() {}\n",
    )
    .unwrap();
    let out = run("find_symbol", json!({"name": "run"}), &tool_ctx(dir.path())).await;
    assert_eq!(
        out.content,
        "a.rs:1-1  function  run  pub fn run() {}\n\
         (other symbols also contain \"run\"; pass a qualified name to narrow)"
    );
}

#[tokio::test]
async fn find_symbol_caps_at_30_and_says_how_many_more() {
    let dir = tempfile::tempdir().unwrap();
    let src: String = (0..35)
        .map(|i| format!("pub fn f{i:02}() {{}}\n"))
        .collect();
    fs::write(dir.path().join("many.rs"), src).unwrap();
    let out = run("find_symbol", json!({"name": "f"}), &tool_ctx(dir.path())).await;
    let lines: Vec<&str> = out.content.lines().collect();
    assert_eq!(lines.len(), 31, "{}", out.content);
    assert_eq!(lines[30], "… and 5 more; pass a qualified name or a kind");
}

#[tokio::test]
async fn read_symbol_returns_the_numbered_body_and_meta() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("a.rs"),
        "// top\n/// Doc.\npub fn target() {\n    1;\n}\npub fn other() {}\n",
    )
    .unwrap();
    let c = tool_ctx(dir.path());
    let out = run("read_symbol", json!({"name": "target"}), &c).await;
    assert!(!out.is_error, "{}", out.content);
    assert_eq!(
        out.content,
        "     2\t/// Doc.\n     3\tpub fn target() {\n     4\t    1;\n     5\t}"
    );
    assert_eq!(out.meta, json!({"path": "a.rs", "start": 2, "end": 5}));
    // the file is re-read at call time, so an edit shows up
    std::thread::sleep(Duration::from_millis(20));
    fs::write(dir.path().join("a.rs"), "pub fn target() {\n    2;\n}\n").unwrap();
    let again = run("read_symbol", json!({"name": "target"}), &c).await;
    assert_eq!(
        again.content,
        "     1\tpub fn target() {\n     2\t    2;\n     3\t}"
    );
    let missing = run("read_symbol", json!({"name": "nope_nope"}), &c).await;
    assert!(missing.is_error);
    assert!(missing.content.contains("no symbol matches nope_nope"));
}

#[tokio::test]
async fn read_symbol_output_is_capped() {
    let dir = tempfile::tempdir().unwrap();
    let body = "    let x = 1;\n".repeat(200);
    fs::write(
        dir.path().join("a.rs"),
        format!("pub fn big() {{\n{body}}}\n"),
    )
    .unwrap();
    let mut c = tool_ctx(dir.path());
    c.max_output_chars = 300;
    let out = run("read_symbol", json!({"name": "big"}), &c).await;
    assert!(out.content.contains("chars omitted"), "{}", out.content);
    assert!(out.content.chars().count() < 400);
}

#[tokio::test]
async fn ambiguous_read_symbol_lists_the_matches() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("a.rs"), "pub fn run() {}\n").unwrap();
    fs::write(dir.path().join("b.rs"), "\n\npub fn run() {}\n").unwrap();
    let c = tool_ctx(dir.path());
    let out = run("read_symbol", json!({"name": "run"}), &c).await;
    assert!(out.is_error);
    assert!(
        out.content.contains("a.rs:1  run") && out.content.contains("b.rs:3  run"),
        "{}",
        out.content
    );
    assert!(out.content.contains("path"), "{}", out.content);
    let picked = run("read_symbol", json!({"name": "run", "path": "b.rs"}), &c).await;
    assert!(!picked.is_error, "{}", picked.content);
    assert_eq!(picked.meta["path"], "b.rs");
    assert_eq!(picked.content, "     3\tpub fn run() {}");
}

#[tokio::test]
async fn find_symbol_notes_looser_matches_after_a_last_segment_match() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("a.rs"),
        "pub struct Game;\nimpl Game {\n    pub fn seat_copy(&self) {}\n    pub fn seat_copy_fast(&self) {}\n}\n",
    )
    .unwrap();
    let out = run(
        "find_symbol",
        json!({"name": "seat_copy"}),
        &tool_ctx(dir.path()),
    )
    .await;
    assert!(
        out.content
            .starts_with("a.rs:3-3  method  Game::seat_copy  ")
            && out.content.ends_with(
                "(other symbols also contain \"seat_copy\"; pass a qualified name to narrow)"
            ),
        "{}",
        out.content
    );
}

#[tokio::test]
async fn read_symbol_path_filters_before_the_tiers() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("a.rs"), "pub fn run() {}\n").unwrap();
    fs::write(
        dir.path().join("b.rs"),
        "pub struct Foo;\nimpl Foo {\n    pub fn run(&self) {}\n}\n",
    )
    .unwrap();
    let out = run(
        "read_symbol",
        json!({"name": "run", "path": "b.rs"}),
        &tool_ctx(dir.path()),
    )
    .await;
    assert!(!out.is_error, "{}", out.content);
    assert_eq!(out.meta["path"], "b.rs");
    assert_eq!(out.content, "     3\t    pub fn run(&self) {}");
}

#[tokio::test]
async fn read_symbol_path_may_be_absolute() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("a.rs"), "pub fn run() {}\n").unwrap();
    fs::create_dir(dir.path().join("sub")).unwrap();
    fs::write(dir.path().join("sub/b.rs"), "\npub fn run() {}\n").unwrap();
    let c = tool_ctx(dir.path());
    // As given, and canonical (on macOS a temp dir sits behind the /var symlink).
    for root in [dir.path().to_path_buf(), dir.path().canonicalize().unwrap()] {
        let abs = root.join("sub").join("b.rs");
        let out = run(
            "read_symbol",
            json!({"name": "run", "path": abs.to_str().unwrap()}),
            &c,
        )
        .await;
        assert!(!out.is_error, "{}: {}", abs.display(), out.content);
        assert_eq!(out.meta["path"], "sub/b.rs");
        assert_eq!(out.content, "     2\tpub fn run() {}");
    }
    let outside = run(
        "read_symbol",
        json!({"name": "run", "path": "../elsewhere.rs"}),
        &c,
    )
    .await;
    assert!(outside.is_error);
    assert!(
        outside.content.contains("outside the workspace"),
        "{}",
        outside.content
    );
    // A Windows-style relative path still works, as it did before paths were resolved.
    let backslash = run(
        "read_symbol",
        json!({"name": "run", "path": "sub\\b.rs"}),
        &c,
    )
    .await;
    assert!(!backslash.is_error, "{}", backslash.content);
    assert_eq!(backslash.meta["path"], "sub/b.rs");
    let wrong_file = run("read_symbol", json!({"name": "walk", "path": "a.rs"}), &c).await;
    assert!(wrong_file.is_error);
    assert_eq!(wrong_file.content, "no symbol named walk in a.rs");
}

#[tokio::test]
async fn read_symbol_names_a_lone_substring_match() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("a.rs"), "pub fn seat_copy_fast() {}\n").unwrap();
    let out = run(
        "read_symbol",
        json!({"name": "seat_copy"}),
        &tool_ctx(dir.path()),
    )
    .await;
    assert!(!out.is_error, "{}", out.content);
    assert_eq!(
        out.content,
        "closest match: seat_copy_fast\n     1\tpub fn seat_copy_fast() {}"
    );
}

#[tokio::test]
async fn find_symbol_has_no_hint_for_a_qualified_query() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("a.rs"),
        "pub struct Game;\nimpl Game {\n    pub fn seat_copy(&self) {}\n    pub fn seat_copy_fast(&self) {}\n}\n",
    )
    .unwrap();
    let out = run(
        "find_symbol",
        json!({"name": "Game::seat_copy"}),
        &tool_ctx(dir.path()),
    )
    .await;
    assert_eq!(
        out.content,
        "a.rs:3-3  method  Game::seat_copy  pub fn seat_copy(&self) {}"
    );
}
