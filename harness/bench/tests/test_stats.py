"""Wilson intervals, seeded bootstrap, pass rules and the summary table."""

import json

import pytest

from labbench.stats import bootstrap_median_diff, effects_text, passed, summary_text, wilson


def test_wilson_known_values():
    assert wilson(20, 25) == pytest.approx((0.609, 0.911), abs=1e-3)


def test_bootstrap_is_seeded():
    assert bootstrap_median_diff([1, 2, 3], [2, 3, 4]) == bootstrap_median_diff(
        [1, 2, 3], [2, 3, 4]
    )


def test_bootstrap_point_estimate_is_median_difference():
    diff, lo, hi = bootstrap_median_diff([1, 2, 3], [2, 3, 4])
    assert diff == 1
    assert lo <= diff <= hi


def _row(
    goal="g1",
    trial=1,
    check_pass=True,
    status="done",
    timed_out=False,
    judge=None,
    elapsed=10.0,
    tokens=100,
    plumbing=False,
):
    return {
        "run_id": "r",
        "model": "stub",
        "goal": goal,
        "trial": trial,
        "exit": 0,
        "status": status,
        "elapsed_s": elapsed,
        "timed_out": timed_out,
        "harness": {"usage": {"prompt": tokens, "completion": 0}},
        "check": {"pass": check_pass},
        "judge": judge,
        "plumbing": plumbing,
    }


def _write_run(path, rows, meta=None):
    path.mkdir(parents=True)
    (path / "results.jsonl").write_text("".join(json.dumps(r) + "\n" for r in rows))
    if meta is not None:
        (path / "meta.json").write_text(json.dumps(meta))
    return path


def _delta_line(text, goal):
    after = text.split("delta", 1)[1].splitlines()
    return next(line for line in after if line.startswith(goal))


def test_timed_out_trial_never_passes():
    assert passed(_row(timed_out=True, status="done")) is False


def test_blocked_passes_and_model_error_fails():
    assert passed(_row(status="blocked")) is True
    assert passed(_row(status="model_error")) is False
    assert passed(_row(status="cancelled")) is False


def test_summary_counts_timeouts_and_blocked_passes(tmp_path):
    run = _write_run(
        tmp_path / "a",
        [
            _row(trial=1, timed_out=True, status="timeout", check_pass=True),
            _row(trial=2, status="blocked"),
        ],
    )
    header = next(line for line in summary_text([run]).splitlines() if line.startswith("goal"))
    assert "timeouts" in header and "blocked" in header
    goal_line = next(line for line in summary_text([run]).splitlines() if line.startswith("g1"))
    assert "1/2" in goal_line  # trial 2 passes, trial 1 (timed out) does not


def test_two_run_summary_marks_overlap(tmp_path):
    a = _write_run(tmp_path / "a", [_row(trial=i, check_pass=i <= 4) for i in range(1, 6)])
    b = _write_run(tmp_path / "b", [_row(trial=i) for i in range(1, 6)])
    line = _delta_line(summary_text([a, b]), "g1")
    assert "overlap" in line
    assert "separate" not in line


def test_two_run_summary_marks_separate(tmp_path):
    a = _write_run(tmp_path / "a", [_row(trial=i, check_pass=False) for i in range(1, 11)])
    b = _write_run(tmp_path / "b", [_row(trial=i) for i in range(1, 11)])
    line = _delta_line(summary_text([a, b]), "g1")
    assert "separate" in line
    assert "overlap" not in line


def test_two_run_summary_bootstraps_tokens_and_wall_time(tmp_path):
    a = _write_run(tmp_path / "a", [_row(trial=i, tokens=100, elapsed=5.0) for i in range(1, 4)])
    b = _write_run(tmp_path / "b", [_row(trial=i, tokens=300, elapsed=7.0) for i in range(1, 4)])
    line = _delta_line(summary_text([a, b]), "g1")
    assert "median s" in line
    assert "median tok" in line
    assert "+200" in line  # median token delta, b - a


def test_summary_prints_wall_hours_and_cost_when_priced(tmp_path):
    meta = {
        "start": "2026-12-04T10:00:00+00:00",
        "end": "2026-12-04T12:00:00+00:00",
        "price_per_hour": 2.5,
    }
    run = _write_run(tmp_path / "a", [_row()], meta=meta)
    text = summary_text([run])
    assert "wall 2.000 h" in text
    assert "cost $5.00" in text


def test_summary_omits_cost_without_price(tmp_path):
    meta = {"start": "2026-12-04T10:00:00+00:00", "end": "2026-12-04T10:30:00+00:00"}
    run = _write_run(tmp_path / "a", [_row()], meta=meta)
    text = summary_text([run])
    assert "wall 0.500 h" in text
    assert "cost" not in text


def test_errors_column_counts_infrastructure_failures(tmp_path):
    rows = [
        _row(trial=1),
        _row(trial=2, status="model_error", check_pass=False),
        _row(trial=3, status="error", check_pass=False),
        _row(trial=4, status="blocked"),
    ]
    text = summary_text([_write_run(tmp_path / "r", rows)])
    header = next(line for line in text.splitlines() if line.startswith("goal"))
    assert "errors" in header
    line = next(ln for ln in text.splitlines() if ln.startswith("g1"))
    timeouts, errors, blocked, pending, refusals = line.split()[-9:-4]
    assert header.split()[-10:-5] == ["timeouts", "errors", "blocked", "pending", "refusals"]
    assert (timeouts, errors, blocked, pending, refusals) == ("0", "2", "1", "0", "0")


def test_summarize_shows_aborted_and_sets(tmp_path):
    meta = {
        "start": "2026-01-01T00:00:00+00:00",
        "end": "2026-01-01T01:00:00+00:00",
        "aborted": "interrupted",
        "sets": ["guards.enabled=false", "guards.loop=false"],
    }
    run = _write_run(tmp_path / "a", [_row()], meta)
    lines = summary_text([run]).splitlines()
    assert lines[1] == "ABORTED: interrupted"
    assert "sets: guards.enabled=false guards.loop=false" in lines
    clean = _write_run(tmp_path / "b", [_row()], {"aborted": None, "sets": []})
    text = summary_text([clean])
    assert "ABORTED" not in text and "sets:" not in text


def test_summarize_has_refusals_column(tmp_path):
    rows = [_row(trial=1), _row(trial=2), _row(trial=3)]
    rows[0]["harness"]["guard_refusals"] = 2
    rows[1]["harness"]["guard_refusals"] = 3
    rows[2]["harness"] = None  # a missing harness result counts as 0
    run = _write_run(tmp_path / "a", rows)
    lines = summary_text([run]).splitlines()
    header = next(line for line in lines if line.startswith("goal"))
    assert "refusals" in header
    cell = header.index("refusals") + len("refusals")
    goal_line = next(line for line in lines if line.startswith("g1"))
    assert goal_line[:cell].split()[-1] == "5"


def test_summary_shows_skipped_search_fail_and_compactions(tmp_path):
    rows = [_row(goal="g2", trial=1), _row(goal="g2", trial=2), _row(goal="g2", trial=3)]
    rows[0]["search_failures"] = 2
    rows[1]["search_failures"] = 1
    rows[0]["harness"].update(compactions=2, summaries=1)
    rows[1]["harness"]["compactions"] = 4
    rows[2].update(status="search_down", harness=None, judge=None)
    rows[2]["check"] = {"pass": False, "skipped": "search down"}
    run = _write_run(tmp_path / "a", rows)
    lines = summary_text([run]).splitlines()
    header = next(line for line in lines if line.startswith("goal"))
    line = next(line for line in lines if line.startswith("g2"))

    def cell(col):
        end = header.index(col) + len(col)
        return line[:end].split()[-1]

    assert line.split()[1] == "2/2"  # the skipped trial is in no n
    assert cell("skipped") == "1"
    assert cell("search fail") == "3"
    assert cell("compactions") == "7"


def test_unknown_search_counts_sum_as_zero(tmp_path):
    rows = [_row(goal="g2", trial=1), _row(goal="g2", trial=2)]
    rows[0].update(searches=None, search_failures=None, search_count_error="DatabaseError: x")
    rows[1]["search_failures"] = 2
    text = summary_text([_write_run(tmp_path / "a", rows)])
    assert "1 trial(s) had unreadable event logs; their search counts are unknown" in text
    header = next(ln for ln in text.splitlines() if ln.startswith("goal"))
    line = next(ln for ln in text.splitlines() if ln.startswith("g2"))
    end = header.index("search fail") + len("search fail")
    assert line[:end].split()[-1] == "2"


def test_summary_counts_valid_trials(tmp_path):
    """Valid: not search_down and no search failure; unknown counts are not valid."""
    rows = [_row(goal="g2", trial=t) for t in range(1, 6)]
    for r in rows:
        r["search_failures"] = 0
    rows[0]["search_failures"] = 1
    rows[1].update(searches=None, search_failures=None, search_count_error="DatabaseError: x")
    rows[2].update(status="search_down", harness=None, judge=None)
    rows[2]["check"] = {"pass": False, "skipped": "search down"}
    # A goal that doesn't search records no search counts: every trial it ran is valid.
    rows += [_row(goal="g1", trial=t) for t in range(1, 4)]
    old = [_row(goal="g2", trial=t) for t in range(1, 3)]  # a pre-S3 run has no search counts
    text = summary_text([_write_run(tmp_path / "a", rows), _write_run(tmp_path / "b", old)])
    lines = text.split("delta")[0].splitlines()  # the tables, not the two-run delta
    header = next(line for line in lines if line.startswith("goal"))
    end = header.index("valid") + len("valid")
    g2, g1, old_g2 = (line[:end].split() for line in lines if line.startswith(("g1", "g2")))
    assert g2[1] == "4/4"
    assert (g2[-1], g1[-1], old_g2[-1]) == ("2", "3", "-")


def _g2_row(trial, judge="pass", share=None, search_failures=0, status="done"):
    row = _row(goal="g2", trial=trial, judge=judge, status=status)
    row["search_failures"] = search_failures
    if share is not None:
        row["judge_detail"] = {
            "items": [True] * 4,
            "claims_supported": int(share * 10),
            "claims_total": 10,
        }
    return row


def test_summary_shows_supported_share_for_g2(tmp_path):
    rows = [_g2_row(1, "fail", 0.8), _g2_row(2, "fail", 0.4), _g2_row(3, "fail")]
    run = _write_run(tmp_path / "r", rows)
    text = summary_text([run])
    assert "supported" in text
    assert "0.60" in text.splitlines()[-2]


def test_summary_supported_is_dash_without_claims(tmp_path):
    run = _write_run(tmp_path / "r", [_g2_row(1, "fail")])
    assert summary_text([run]).splitlines()[-2].split()[-1] == "-"


def _cells(tmp_path, shares, passes):
    """Four run dirs; shares/passes are per-cell values applied to every trial."""
    runs = []
    for i, (share, ok) in enumerate(zip(shares, passes, strict=True)):
        rows = [_g2_row(t, "pass" if ok else "fail", share) for t in range(1, 6)]
        runs.append(_write_run(tmp_path / f"c{i}", rows))
    return runs


def test_effects_computes_main_effects_with_intervals(tmp_path):
    runs = _cells(tmp_path, [0.8, 0.8, 0.4, 0.4], [True, True, False, False])
    text = effects_text(runs)
    assert "supported  rule         +0.40 [+0.40, +0.40]" in text
    assert "supported  guard        +0.00 [+0.00, +0.00]" in text
    assert "supported  interaction  +0.00 [+0.00, +0.00]" in text
    assert "pass rate  rule         +1.00 [+1.00, +1.00]" in text
    assert effects_text(runs) == text  # seeded


def test_effects_leaves_out_search_down_trials(tmp_path):
    runs = _cells(tmp_path, [0.8, 0.8, 0.4, 0.4], [True, True, False, False])
    rows = [_g2_row(t, "pass", 0.8) for t in range(1, 4)]
    rows.append(_g2_row(9, "fail", 0.1, search_failures=2, status="search_down"))
    runs[0] = _write_run(tmp_path / "down", rows)
    lines = effects_text(runs).splitlines()
    assert lines[2].split()[:9] == ["rule", "on,", "guard", "on", "3", "3", "0", "0", "0"]


def test_effects_counts_pending_and_unknown_search_failures(tmp_path):
    runs = _cells(tmp_path, [0.8, 0.8, 0.4, 0.4], [True, True, False, False])
    rows = [
        _g2_row(1, "pending"),
        _g2_row(2, "pass", 0.8, search_failures=2),
        _g2_row(3, "pass", 0.8, search_failures=None),
    ]
    runs[0] = _write_run(tmp_path / "mix", rows)
    first = effects_text(runs).splitlines()[2].split()
    assert first[4:] == ["2", "2", "1", "1", "1"]


def test_effects_empty_measure_is_na(tmp_path):
    runs = _cells(tmp_path, [None] * 4, [True, True, False, False])
    text = effects_text(runs)
    assert "supported  rule         n/a" in text
    assert (
        "pass rate  rule" in text and "n/a" not in text.split("pass rate")[1].split("supported")[0]
    )


def test_effects_missing_run_is_an_error(tmp_path):
    runs = _cells(tmp_path, [0.8] * 4, [True] * 4)
    with pytest.raises(ValueError, match="no such run"):
        effects_text(runs[:3] + [tmp_path / "nope"])
    with pytest.raises(ValueError, match="no g1 rows"):
        effects_text(runs, goal="g1")
