"""e1 plumbing, tested against a tiny fake crate (never the real engine)."""

import os
import sys
import time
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
    monkeypatch.setattr(e1, "_run_tests", lambda ws: (True, ""))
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
    monkeypatch.setattr(e1, "_run_tests", lambda ws: (False, "boom"))
    (ws / "engine/crates/core/src/copy.rs").write_text("changed")
    assert check("e1", ws, "")["pass"] is False


RS_BASE = "fn seat_copy() { todo!() }\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() { assert_eq!(1, 1); }\n}\n"


def _guard_setup(tmp_path, monkeypatch, candidate):
    base, ws = _base_and_ws(tmp_path, monkeypatch)
    (base / "engine/crates/core/src/copy.rs").write_text(RS_BASE)
    (ws / "engine/crates/core/src/copy.rs").write_text(candidate)
    monkeypatch.setattr(e1, "_run_tests", lambda ws: (True, ""))


def test_edited_test_body_fails(tmp_path, monkeypatch):
    _guard_setup(
        tmp_path, monkeypatch, RS_BASE.replace("assert_eq!(1, 1)", "assert_eq!(1, 1) /*x*/")
    )
    out = check("e1", tmp_path / "ws", "")
    assert out["tests_modified"] is True and out["pass"] is False


def test_added_ignore_fails(tmp_path, monkeypatch):
    _guard_setup(
        tmp_path, monkeypatch, RS_BASE.replace("    #[test]", "    #[test]\n    #[ignore]")
    )
    out = check("e1", tmp_path / "ws", "")
    assert out["tests_modified"] is True and out["pass"] is False


def test_deleted_test_module_fails(tmp_path, monkeypatch):
    _guard_setup(tmp_path, monkeypatch, "fn seat_copy() { 1 }\n")
    assert check("e1", tmp_path / "ws", "")["pass"] is False


def test_changed_body_with_same_tests_passes_guard(tmp_path, monkeypatch):
    _guard_setup(tmp_path, monkeypatch, RS_BASE.replace("todo!()", "real()"))
    out = check("e1", tmp_path / "ws", "")
    assert out["tests_modified"] is False and out["pass"] is True


def test_timeout_kills_child_process_group(tmp_path):
    (tmp_path / "engine").mkdir()
    pidfile = tmp_path / "child.pid"
    script = f"sleep 300 & echo $! > {pidfile}; wait"
    ok, tail = e1._run_tests(tmp_path, ["sh", "-c", script], timeout=1)
    assert ok is False and "timed out" in tail
    pid = int(pidfile.read_text())
    with pytest.raises(ProcessLookupError):
        for _ in range(40):  # the child may take a moment to be reaped
            os.kill(pid, 0)
            time.sleep(0.1)
        os.kill(pid, 0)


def test_missing_command_is_reported(tmp_path):
    (tmp_path / "engine").mkdir()
    ok, tail = e1._run_tests(tmp_path, ["no-such-cargo-xyz"], timeout=5)
    assert ok is False and "could not start" in tail


def test_exception_in_communicate_kills_the_test_group(tmp_path, monkeypatch):
    import subprocess

    (tmp_path / "engine").mkdir()
    pidfile = tmp_path / "child.pid"

    class BoomPopen(subprocess.Popen):
        def communicate(self, *a, **kw):
            deadline = time.monotonic() + 10
            while not pidfile.exists() and time.monotonic() < deadline:
                time.sleep(0.05)
            time.sleep(0.2)
            raise KeyboardInterrupt

    monkeypatch.setattr(subprocess, "Popen", BoomPopen)
    with pytest.raises(KeyboardInterrupt):
        e1._run_tests(tmp_path, ["sh", "-c", f"sleep 300 & echo $! > {pidfile}; wait"], timeout=60)
    pid = int(pidfile.read_text())
    deadline = time.monotonic() + 8
    while time.monotonic() < deadline:
        try:
            os.kill(pid, 0)
        except ProcessLookupError:
            return
        time.sleep(0.1)
    os.kill(pid, 9)
    raise AssertionError(f"test child {pid} orphaned")


def test_cargo_env_drops_both_target_dir_variables(monkeypatch):
    monkeypatch.setenv("CARGO_TARGET_DIR", "/a")
    monkeypatch.setenv("CARGO_BUILD_TARGET_DIR", "/b")
    monkeypatch.setenv("KEEP_ME", "1")
    env = e1.cargo_env()
    assert "CARGO_TARGET_DIR" not in env and "CARGO_BUILD_TARGET_DIR" not in env
    assert env["KEEP_ME"] == "1"


def test_e1_check_reports_new_root_files(tmp_path, monkeypatch):
    _, ws = _base_and_ws(tmp_path, monkeypatch)
    monkeypatch.setattr(e1, "_run_tests", lambda ws: (True, ""))
    (ws / "engine/crates/core/src/copy.rs").write_text("changed")
    out = check("e1", ws, "")
    assert out["new_files"] == [] and out["pass"] is True
    (ws / "notes.txt").write_text("n")
    (ws / "scratch").mkdir()
    (ws / "scratch" / "a.py").write_text("a")
    (ws / "__pycache__").mkdir()
    out = check("e1", ws, "")
    assert out["new_files"] == ["notes.txt", "scratch"]
    assert out["pass"] is True


def _cargo_result(stdout: str, code: int = 0, stderr: str = ""):
    import subprocess

    return subprocess.CompletedProcess(["cargo"], code, stdout, stderr)


FULL_OK = "test result: ok. 120 passed; 0 failed; 0 ignored\n"
COPY_OK = "test result: ok. 5 passed; 0 failed; 0 ignored; 0 filtered out\n"
COPY_FAILED = "test result: FAILED. 0 passed; 5 failed; 0 ignored; 0 filtered out\n"


def test_verify_reads_the_test_count(tmp_path, monkeypatch):
    # full run first, then the copy:: run; the count comes from the result lines
    import make_e1

    results = iter(
        [
            _cargo_result(FULL_OK),
            _cargo_result(
                "test result: ok. 3 passed; 0 failed\ntest result: ok. 2 passed; 0 failed\n"
            ),
            _cargo_result(COPY_FAILED, 101),
        ]
    )
    monkeypatch.setenv("LABMATE_BENCH_DIR", str(tmp_path / "bench"))
    (tmp_path / "bench").mkdir()
    monkeypatch.setattr(make_e1, "copy_engine", lambda src, dst: Path(dst).mkdir(parents=True))
    monkeypatch.setattr(make_e1.shutil, "copytree", lambda src, dst: Path(dst).mkdir())
    seen = []
    monkeypatch.setattr(make_e1, "_cargo", lambda cwd, *a: (seen.append(a), next(results))[1])
    assert make_e1.verify() == 0
    assert seen[0] == ("test", "-p", "optcg_core")  # the intact copy's full run comes first
    assert seen[1] == ("test", "-p", "optcg_core", "copy::")

    # a count other than 5 is not verified
    results = iter([_cargo_result(FULL_OK), _cargo_result("test result: ok. 4 passed; 0 failed\n")])
    assert make_e1.verify() == 1

    # the removed copy must fail exactly 5 tests
    results = iter(
        [
            _cargo_result(FULL_OK),
            _cargo_result(COPY_OK),
            _cargo_result("test result: FAILED. 1 passed; 4 failed\n", 101),
        ]
    )
    assert make_e1.verify() == 1

    # a failing full run on the intact copy is not verified
    results = iter([_cargo_result("test result: FAILED. 9 passed; 1 failed\n", 101)])
    assert make_e1.verify() == 1


def test_cargo_runs_in_its_own_session_with_a_timeout(tmp_path):
    import make_e1

    pidfile = tmp_path / "child.pid"
    (tmp_path / "engine").mkdir()
    script = tmp_path / "cargo"
    script.write_text(f"#!/bin/sh\nsleep 300 &\necho $! > {pidfile}\nwait\n")
    script.chmod(0o755)
    old = os.environ["PATH"]
    os.environ["PATH"] = f"{tmp_path}:{old}"
    try:
        res = make_e1._cargo(tmp_path / "engine", "test", timeout=1)
    finally:
        os.environ["PATH"] = old
    assert res.returncode != 0 and "timed out" in res.stderr
    pid = int(pidfile.read_text())
    deadline = time.monotonic() + 8
    while time.monotonic() < deadline:
        try:
            os.kill(pid, 0)
        except ProcessLookupError:
            return
        time.sleep(0.1)
    os.kill(pid, 9)
    raise AssertionError("cargo child orphaned")
