"""e1 plumbing, tested against a tiny fake crate (never the real engine)."""

import sys
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "e1"))

from make_e1 import copy_engine, remove_body  # noqa: E402

from labbench import e1  # noqa: E402
from labbench.checks import check  # noqa: E402

FAKE_RS = r"""use std::fmt;

impl Game {
    /// A copy as `seat` sees it.
    /// Second doc line.
    pub fn seat_copy(&self, seat: Seat, seed: u64) -> Game {
        let nested = { 1 };
        if nested > 0 { let _ = "}"; }
        // a comment with a brace {
        /* block { comment */
        let _c = '}';
        let _r = r#"raw } text"#;
        let mut copy = self.clone();
        copy
    }

    pub fn next_fn(&self) -> u8 {
        7
    }
}
"""

LIFETIME_RS = r"""impl Game {
    /// Doc.
    pub fn seat_copy(&self, seat: Seat, seed: u64) -> Game {
        let s: &'static str = "x";
        let open = '{';
        let esc = '\'';
        let nl = '\n';
        let uni = '\u{7b}';
        let r = &'static_ref;
        if open == '{' { drop(s); }
        self.clone()
    }

    fn next_fn<'a>(x: &'a str) -> &'a str { x }
}
"""

SIG = "pub fn seat_copy(&self, seat: Seat, seed: u64) -> Game {"
TODO = 'todo!("e1: implement seat_copy")'


def test_remove_body_keeps_signature_and_doc():
    out = remove_body(FAKE_RS, "seat_copy")
    assert SIG in out and TODO in out
    assert "/// A copy as `seat` sees it." in out and "/// Second doc line." in out
    assert "fn next_fn" in out and "nested" not in out and "self.clone()" not in out
    assert out.count("{") == out.count("}")


def test_remove_body_handles_lifetimes_and_char_braces():
    out = remove_body(LIFETIME_RS, "seat_copy")
    assert TODO in out and "fn next_fn<'a>(x: &'a str) -> &'a str { x }" in out
    assert "static_ref" not in out and "drop(s)" not in out


def test_remove_body_unknown_fn_raises():
    with pytest.raises(ValueError):
        remove_body(FAKE_RS, "nope")


def _fake_tree(root: Path) -> None:
    for rel in [
        "engine/Cargo.toml",
        "engine/crates/core/src/copy.rs",
        "engine/target/debug/big.bin",
        "engine/card-art/a.png",
        "engine/recordings-1.45b/r.json",
        "engine/recordings/r.json",
        "engine/playtests/p.txt",
        "engine/reports/r.md",
        "data/cards_dump.jsonl",
        "data/card_text.jsonl",
        "data/replays/huge.json",
        "decks/rocks.txt",
    ]:
        p = root / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text("x")


def test_copy_excludes_heavy_dirs(tmp_path):
    src, dst = tmp_path / "src", tmp_path / "dst"
    _fake_tree(src)
    copy_engine(src, dst)
    got = sorted(str(p.relative_to(dst)) for p in dst.rglob("*") if p.is_file())
    assert got == [
        "data/card_text.jsonl",
        "data/cards_dump.jsonl",
        "decks/rocks.txt",
        "engine/Cargo.toml",
        "engine/crates/core/src/copy.rs",
    ]


def _base_and_ws(tmp_path, monkeypatch):
    base = tmp_path / "base"
    _fake_tree(base)
    ws = tmp_path / "ws"
    monkeypatch.setenv("LABMATE_BENCH_DIR", str(tmp_path / "bench"))
    (tmp_path / "bench").mkdir()
    (tmp_path / "bench" / "e1-base").symlink_to(base)
    e1.prepare(ws)
    return base, ws


def test_prepare_copies_base_and_brief(tmp_path, monkeypatch):
    _, ws = _base_and_ws(tmp_path, monkeypatch)
    assert (ws / "engine/crates/core/src/copy.rs").read_text() == "x"
    assert (ws / "E1_TASK.md").read_text().strip()


def test_check_flags_extra_changed_file(tmp_path, monkeypatch):
    _, ws = _base_and_ws(tmp_path, monkeypatch)
    monkeypatch.setattr(e1, "_run_tests", lambda ws: True)
    (ws / "engine/crates/core/src/copy.rs").write_text("changed")
    out = check("e1", ws, "")
    assert out["changed_files"] == ["engine/crates/core/src/copy.rs"] and out["pass"] is True
    (ws / "engine/crates/core/src/lib.rs").write_text("sneaky")
    (ws / "engine/target/debug/big.bin").write_text("ignored")
    out = check("e1", ws, "")
    assert out["changed_files"] == [
        "engine/crates/core/src/copy.rs",
        "engine/crates/core/src/lib.rs",
    ]
    assert out["pass"] is False


def test_check_fails_when_tests_fail(tmp_path, monkeypatch):
    _, ws = _base_and_ws(tmp_path, monkeypatch)
    monkeypatch.setattr(e1, "_run_tests", lambda ws: False)
    (ws / "engine/crates/core/src/copy.rs").write_text("changed")
    assert check("e1", ws, "")["pass"] is False
