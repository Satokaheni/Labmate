"""Outcome checks for goals g1-g5, ported from model-round/fixtures.py.

Each test builds a workspace in tmp_path, so no test touches the real
workspace. The known-good fixes below are the minimal correct bodies.
"""

import tomllib
from pathlib import Path

import pytest

from labbench.checks import answer_urls, check
from labbench.fixtures import FIXTURE_DIR, reset

FIXED_AVERAGE = "def average(nums):\n    return sum(nums) / len(nums)\n"
FIXED_FACTORIAL = (
    "def factorial(n):\n"
    "    result = 1\n"
    "    for i in range(1, n + 1):\n"
    "        result *= i\n"
    "    return result\n"
)
FIXED_NORMALIZE = (
    "def normalize(xs):\n"
    "    if not xs:\n"
    "        return []\n"
    "    total = sum(xs)\n"
    "    return [x / total for x in xs]\n"
)
VALID_SKELETON = (
    "\\documentclass{article}\n"
    "\\title{Aggregating LLM Judge Scores for Empathy Evaluation}\n"
    "\\begin{document}\n"
    "\\begin{abstract}TODO\\end{abstract}\n"
    "\\section{Introduction}\n"
    "\\section{Related Work}\n"
    "\\section{Method}\n"
    "\\section{Experiments}\n"
    "\\section{Results}\n"
    "\\section{Discussion}\n"
    "\\section{Conclusion}\n"
    "\\end{document}\n"
)


def test_reset_empties_workspace_and_writes_four_fixtures(tmp_path):
    (tmp_path / "stray.txt").write_text("left over")
    (tmp_path / "sub").mkdir()
    reset(tmp_path)
    assert sorted(p.name for p in tmp_path.iterdir()) == [
        "ab_buggy.py",
        "ab_factorial.py",
        "ab_multi.py",
        "ab_off.py",
    ]
    for name in ["ab_buggy.py", "ab_factorial.py", "ab_multi.py", "ab_off.py"]:
        assert (tmp_path / name).read_text() == (FIXTURE_DIR / name).read_text()


def test_g1_fixed_passes(tmp_path):
    reset(tmp_path)
    (tmp_path / "ab_buggy.py").write_text(FIXED_AVERAGE)
    assert check("g1", tmp_path, "")["pass"]


def test_g1_untouched_fails(tmp_path):
    reset(tmp_path)
    assert not check("g1", tmp_path, "")["pass"]


def test_g1_touching_other_fixture_fails(tmp_path):
    reset(tmp_path)
    (tmp_path / "ab_buggy.py").write_text(FIXED_AVERAGE)
    (tmp_path / "ab_multi.py").write_text("# edited\n")
    result = check("g1", tmp_path, "")
    assert result["pass"] is False
    assert result["unrelated_changed"] == ["ab_multi.py"]


def test_g2_needs_two_urls(tmp_path):
    reset(tmp_path)
    one = check("g2", tmp_path, "See https://example.org/a for details.")
    assert one["pass"] is False
    assert one["n_urls"] == 1
    two = check(
        "g2",
        tmp_path,
        "See https://example.org/a and https://example.net/b, then https://example.org/a again.",
    )
    assert two["pass"] is True
    assert two["n_urls"] == 2


def test_g2_fails_when_a_fixture_changed(tmp_path):
    reset(tmp_path)
    (tmp_path / "ab_off.py").write_text("# edited\n")
    result = check("g2", tmp_path, "https://example.org/a https://example.net/b")
    assert result["pass"] is False
    assert result["unrelated_changed"] == ["ab_off.py"]


def test_g3_new_extra_file_fails(tmp_path):
    reset(tmp_path)
    (tmp_path / "skeleton.tex").write_text(VALID_SKELETON)
    (tmp_path / "notes.md").write_text("scratch")
    result = check("g3", tmp_path, "")
    assert result["pass"] is False
    assert result["new_files"] == ["notes.md"]


def test_g3_valid_skeleton_passes(tmp_path):
    reset(tmp_path)
    (tmp_path / "skeleton.tex").write_text(VALID_SKELETON)
    result = check("g3", tmp_path, "")
    assert result["pass"] is True
    assert result["missing"] == []


def test_g3_missing_section_fails(tmp_path):
    reset(tmp_path)
    (tmp_path / "skeleton.tex").write_text(VALID_SKELETON.replace("Discussion", "Talk"))
    result = check("g3", tmp_path, "")
    assert result["pass"] is False
    assert result["missing"] == ["Discussion"]


def test_g4_known_good_fix_passes(tmp_path):
    reset(tmp_path)
    (tmp_path / "ab_factorial.py").write_text(FIXED_FACTORIAL)
    assert check("g4", tmp_path, "")["pass"]


def test_g5_known_good_fix_passes(tmp_path):
    reset(tmp_path)
    (tmp_path / "ab_multi.py").write_text(FIXED_NORMALIZE)
    assert check("g5", tmp_path, "")["pass"]


def test_g5_wrong_normalize_fails(tmp_path):
    reset(tmp_path)
    (tmp_path / "ab_multi.py").write_text("def normalize(xs):\n    return xs\n")
    assert check("g5", tmp_path, "")["pass"] is False


def test_check_never_raises_on_syntax_error(tmp_path):
    reset(tmp_path)
    (tmp_path / "ab_buggy.py").write_text("def (\n")
    result = check("g1", tmp_path, "")
    assert result["pass"] is False
    assert "err" in result


def test_goals_toml_has_six_goals_with_expected_fields():
    goals_path = Path(__file__).resolve().parent.parent / "labbench" / "goals.toml"
    goals = tomllib.loads(goals_path.read_text())["goals"]
    assert sorted(goals) == ["e1", "g1", "g2", "g3", "g4", "g5"]
    for gid, goal in goals.items():
        if gid == "e1":
            assert (goal["cap_s"], goal["trials"], goal["needs"], goal["judge"]) == (
                2700,
                3,
                ["cargo"],
                False,
            )
            assert "{ws}/E1_TASK.md" in goal["prompt"]
            continue
        assert "$WS" not in goal["prompt"], gid
        if gid != "g2":  # g2 is a research question with no workspace path
            assert "{ws}" in goal["prompt"], gid
        assert goal["cap_s"] == 600
        assert goal["trials"] == 5
        assert isinstance(goal["needs"], list)
        assert isinstance(goal["judge"], bool)
    assert goals["g2"]["needs"] == ["searxng"]
    assert goals["g2"]["judge"] is True
    assert goals["g1"]["judge"] is False


# R40: g2 counts URLs with the same rule as the Rust guard's `answer_urls`.
def test_g2_counts_bare_links_not_arxiv_ids(tmp_path):
    reset(tmp_path)
    bare = (
        "Sources: arxiv.org/abs/2306.05685, arxiv.org/abs/2510.27106 and "
        "nature.com/articles/s42256-025-01169-6."
    )
    result = check("g2", tmp_path, bare)
    assert result["n_urls"] == 3
    assert result["pass"] is True
    ids = check("g2", tmp_path, "See arXiv:2406.12624 and arXiv:2404.13076.")
    assert ids["n_urls"] == 0
    assert ids["pass"] is False


def test_g2_url_rule_matches_the_rust_guard(tmp_path):
    reset(tmp_path)
    text = (
        "https://WWW.Example.org/A/ http://example.org/A mail me@site.com/x "
        "see ./lib.rs/foo and ab.cd/c) docs.rs (no path) www.example.net/p"
    )
    result = check("g2", tmp_path, text)
    # scheme URLs normalize to one entry; `@`- and `.`-preceded links and path-less hosts are out
    assert result["urls"] == ["ab.cd/c", "example.net/p", "example.org/A"]


MARKDOWN_URL_CASES = [
    "[https://a.org/x](https://a.org/x)",
    "[a.org/x](https://a.org/x)",
    "**https://a.org/x**",
    "*a.org/x*",
    "_a.org/x_",
    "<https://a.org/x>",
]


@pytest.mark.parametrize("text", MARKDOWN_URL_CASES)
def test_answer_urls_see_through_markdown(text):
    assert answer_urls(text) == ["a.org/x"]
    assert answer_urls("foo_a.org/x and snake_case.org/y") == []


def test_g2_markdown_urls_match_the_rust_guard(tmp_path):
    reset(tmp_path)
    result = check("g2", tmp_path, " ".join(MARKDOWN_URL_CASES))
    assert result["urls"] == ["a.org/x"]


# Parked M2: a candidate that never returns must not hang the runner.
def test_looping_candidate_fails_check_within_timeout(tmp_path):
    import time

    reset(tmp_path)
    (tmp_path / "ab_buggy.py").write_text("while True:\n    pass\n")
    t0 = time.monotonic()
    result = check("g1", tmp_path, "")
    assert time.monotonic() - t0 < 15
    assert result["pass"] is False
    assert result["check_error"] == "candidate timed out"


def test_crashing_candidate_reports_the_last_line(tmp_path):
    reset(tmp_path)
    (tmp_path / "ab_buggy.py").write_text("import os\nos.write(2, b'boom\\n')\nos._exit(3)\n")
    result = check("g1", tmp_path, "")
    assert result["pass"] is False
    assert result["check_error"].startswith("candidate crashed: ")
    assert "boom" in result["check_error"]
