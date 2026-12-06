"""Build and verify the e1 base: the game engine with Game::seat_copy's body removed.

    python make_e1.py build    # copy the engine, remove the body
    python make_e1.py verify   # prove all 5 copy tests pass before removal and fail after it

Only reads ~/Work/optcg-ai (a file copy, never git, never a write there). Everything is written
under $LABMATE_BENCH_DIR and must never be committed or uploaded.
"""

from __future__ import annotations

import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

from labbench.e1 import TARGET, base_dir, bench_dir, cargo_env  # noqa: E402

SOURCE = Path.home() / "Work" / "optcg-ai"
DATA_FILES = ["cards_dump.jsonl", "card_text.jsonl"]
EXCLUDED = {"target", "card-art", "recordings", "playtests", "reports"}
CARGO_TIMEOUT_S = 1500
FN = "seat_copy"
TODO = 'todo!("e1: implement seat_copy")'
TESTS = [
    "seat_copy_rules_out_its_own_cards_names",
    "seat_copy_checks_hold_on_scrambled_positions",
    "seat_copy_redeals_cards_known_but_not_placed_among_their_places",
    "seat_copy_redeals_face_down_life_for_both_owners",
    "seat_copy_randomness_comes_only_from_its_own_seed",
]


def _skip_engine(name: str) -> bool:
    return name in EXCLUDED or name.startswith("recordings")


def copy_engine(src: Path, dst: Path) -> None:
    """Copy src/engine, src/decks and the two card data files into dst, minus heavy folders."""
    src, dst = Path(src), Path(dst)

    def ignore(_dir, names):
        return [n for n in names if _skip_engine(n)]

    shutil.copytree(src / "engine", dst / "engine", ignore=ignore)
    shutil.copytree(src / "decks", dst / "decks")
    (dst / "data").mkdir(parents=True, exist_ok=True)
    for name in DATA_FILES:
        shutil.copyfile(src / "data" / name, dst / "data" / name)


def _skip_literal(s: str, i: int) -> int:
    """If a string, char literal or comment starts at s[i], return the index just past it, else i."""
    c = s[i]
    if s.startswith("//", i):
        end = s.find("\n", i)
        return len(s) if end < 0 else end
    if s.startswith("/*", i):
        depth, i = 1, i + 2
        while i < len(s) and depth:
            if s.startswith("/*", i):
                depth, i = depth + 1, i + 2
            elif s.startswith("*/", i):
                depth, i = depth - 1, i + 2
            else:
                i += 1
        return i
    if c == "r" and (i == 0 or not (s[i - 1].isalnum() or s[i - 1] == "_")):
        m = re.compile(r'r(#*)"').match(s, i)
        if m:
            end = s.find('"' + m.group(1), m.end())
            return len(s) if end < 0 else end + 1 + len(m.group(1))
    if c == '"':
        i += 1
        while i < len(s) and s[i] != '"':
            i += 2 if s[i] == "\\" else 1
        return i + 1
    if c == "'":
        # A char literal closes within 4 characters; anything else is a lifetime.
        if s[i + 1 : i + 2] == "\\":
            if s.startswith("\\u{", i + 1):
                end = s.find("}", i + 4)
                if end > 0 and s[end + 1 : end + 2] == "'":
                    return end + 2
            elif s[i + 3 : i + 4] == "'":
                return i + 4
        elif s[i + 2 : i + 3] == "'":
            return i + 3
    return i


def remove_body(src: str, fn: str) -> str:
    """Replace the body of `pub fn <fn>` with a todo!, keeping its doc comment and signature."""
    m = re.search(rf"pub fn {re.escape(fn)}\b", src)
    if not m:
        raise ValueError(f"no pub fn {fn}")
    open_at = i = src.index("{", m.end())
    depth = 0
    while i < len(src):
        skipped = _skip_literal(src, i)
        if skipped != i:
            i = skipped
            continue
        if src[i] == "{":
            depth += 1
        elif src[i] == "}":
            depth -= 1
            if depth == 0:
                break
        i += 1
    else:
        raise ValueError(f"unbalanced braces in {fn}")
    line_start = src.rfind("\n", 0, m.start()) + 1
    indent = src[line_start : m.start()]
    return f"{src[: open_at + 1]}\n{indent}    {TODO}\n{indent}{src[i:]}"


def _cargo(cwd: Path, *args: str, timeout: float = CARGO_TIMEOUT_S) -> subprocess.CompletedProcess:
    """Run cargo in its own session; on timeout kill the whole group and report it on stderr."""
    from labbench.runner import _kill_and_release, _kill_group

    proc = subprocess.Popen(
        ["cargo", *args],
        cwd=cwd,
        env=cargo_env(),
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        errors="replace",
        start_new_session=True,
    )
    try:
        try:
            out, err = proc.communicate(timeout=timeout)
        except subprocess.TimeoutExpired:
            _kill_group(proc)
            out, err = proc.communicate()
            return subprocess.CompletedProcess(
                proc.args, -1, out, f"timed out after {timeout}s\n{err}"
            )
    except BaseException:
        _kill_and_release(proc)
        raise
    return subprocess.CompletedProcess(proc.args, proc.returncode, out, err)


def build() -> None:
    base = base_dir()
    if base.exists():
        shutil.rmtree(base)
    copy_engine(SOURCE, base)
    path = base / TARGET
    path.write_text(remove_body(path.read_text(), FN))
    size = sum(f.stat().st_size for f in base.rglob("*") if f.is_file())
    print(f"built {base} ({size / 1e6:.1f} MB)")


def _counts(stdout: str, outcome: str, field: str) -> int:
    """Sum the `<field>` count over every `test result: <outcome>.` line."""
    pattern = rf"test result: {outcome}\..*?(\d+) {field}"
    return sum(int(n) for n in re.findall(pattern, stdout))


def verify() -> int:
    with tempfile.TemporaryDirectory(dir=bench_dir()) as tmp:
        scratch = Path(tmp) / "orig"
        copy_engine(SOURCE, scratch)
        start = time.time()
        full = _cargo(scratch / "engine", "test", "-p", "optcg_core")
        print(f"full test run before removal: exit {full.returncode} in {time.time() - start:.0f}s")
        if full.returncode != 0:
            print(full.stdout[-2000:], full.stderr[-2000:])
            print("E1 NOT VERIFIED: the intact copy's full test run should pass")
            return 1
        start = time.time()
        before = _cargo(scratch / "engine", "test", "-p", "optcg_core", "copy::")
        passed = _counts(before.stdout, "ok", "passed")
        print(f"copy tests before removal: exit {before.returncode}, {passed} passed")
        if before.returncode != 0 or passed != len(TESTS):
            print(before.stdout[-2000:], before.stderr[-2000:])
            print("E1 NOT VERIFIED: all 5 copy tests should pass before removal")
            return 1
    with tempfile.TemporaryDirectory(dir=bench_dir()) as tmp:
        scratch = Path(tmp) / "removed"
        shutil.copytree(base_dir(), scratch)
        after = _cargo(scratch / "engine", "test", "-p", "optcg_core", "copy::")
        failed = _counts(after.stdout, "FAILED", "failed")
        print(f"after removal: exit {after.returncode}, {failed} failed")
        if "error[" in after.stderr or after.returncode == 0 or failed != len(TESTS):
            print(after.stdout[-2000:], after.stderr[-2000:])
            print("E1 NOT VERIFIED: expected a clean compile and all 5 copy tests failing")
            return 1
    print("E1 VERIFIED")
    return 0


def main(argv: list[str]) -> int:
    if len(argv) != 2 or argv[1] not in {"build", "verify"}:
        print(__doc__)
        return 2
    bench_dir().mkdir(parents=True, exist_ok=True)
    if argv[1] == "build":
        build()
        return 0
    return verify()


if __name__ == "__main__":
    sys.exit(main(sys.argv))
