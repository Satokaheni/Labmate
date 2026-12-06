"""Graded g2 verdicts: items and claim counts next to pass/fail."""

import json

import pytest

from labbench import judge


def _run(tmp_path):
    row = {"goal": "g2", "trial": 1, "judge": "pending", "status": "done"}
    (tmp_path / "results.jsonl").write_text(json.dumps(row) + "\n")
    return tmp_path


def test_record_stores_items_and_claims(tmp_path):
    out = _run(tmp_path)
    judge.record(out, "g2", 1, "fail", "weak", items=[True, True, False, True], claims=(9, 12))
    detail = {"items": [True, True, False, True], "claims_supported": 9, "claims_total": 12}
    row = json.loads((out / "results.jsonl").read_text())
    assert row["judge"] == "fail"
    assert row["judge_detail"] == detail
    stored = json.loads((out / "judge" / "g2-t1.json").read_text())
    assert stored["items"] == detail["items"]
    assert stored["claims_supported"] == 9


def test_verdict_without_detail_is_unchanged(tmp_path):
    out = _run(tmp_path)
    judge.record(out, "g2", 1, "pass", "ok")
    assert "judge_detail" not in json.loads((out / "results.jsonl").read_text())


def test_pass_with_a_failed_item_is_rejected(tmp_path):
    with pytest.raises(ValueError, match="failed item"):
        judge.record(_run(tmp_path), "g2", 1, "pass", "x", items=[True, False, True, True])


def test_fail_with_every_item_true_is_rejected(tmp_path):
    with pytest.raises(ValueError, match="failed item"):
        judge.record(_run(tmp_path), "g2", 1, "fail", "x", items=[True] * 4)


def test_items_must_have_four_entries(tmp_path):
    with pytest.raises(ValueError, match="4 entries"):
        judge.record(_run(tmp_path), "g2", 1, "fail", "x", items=[False])


@pytest.mark.parametrize("claims", [(1, 0), (-1, 3), (4, 3)])
def test_claims_outside_range_are_rejected(tmp_path, claims):
    out = _run(tmp_path)
    with pytest.raises(ValueError, match="claims"):
        judge.record(out, "g2", 1, "fail", "x", claims=claims)
    assert json.loads((out / "results.jsonl").read_text())["judge"] == "pending"


def test_re_record_without_detail_clears_stale_detail(tmp_path):
    out = _run(tmp_path)
    judge.record(out, "g2", 1, "fail", "a", items=[True, False, True, True], claims=(3, 4))
    judge.record(out, "g2", 1, "pass", "b")
    row = json.loads((out / "results.jsonl").read_text())
    assert row["judge"] == "pass"
    assert "judge_detail" not in row
    stored = json.loads((out / "judge" / "g2-t1.json").read_text())
    assert "items" not in stored and "claims_total" not in stored
