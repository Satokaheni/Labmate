"""Blind judging: the set hides the arm, and unblind records graded verdicts."""

import json
import re
import sqlite3

import pytest

from labbench import blind

MODEL = "secret-model-9b"
SYSTEM = "You are a meticulous research assistant, follow the secret protocol."


def _make_run(root, name, trials=(1, 2), status="done", long_result=False):
    run = root / name
    rows = []
    for t in trials:
        tdir = run / "trials" / f"g2-t{t}"
        ws = tdir / "ws"
        ws.mkdir(parents=True)
        (tdir / "answer.txt").write_text(f"Answer {t}, see {ws}/notes.md and {run}/x")
        conn = sqlite3.connect(tdir / "events.db")
        conn.execute("CREATE TABLE events(seq INTEGER PRIMARY KEY, kind TEXT, payload TEXT)")
        evs = [
            ("system_prompt", {"text": SYSTEM, "model": MODEL}),
            ("tool_call", {"id": "c1", "name": "web_fetch", "arguments": {"url": f"{ws}/a"}}),
            (
                "tool_result",
                {
                    "id": "c1",
                    "name": "web_fetch",
                    "content": "short result",
                    "full_content": "FULL " + "z" * 9000 if long_result else None,
                },
            ),
            ("guard", {"text": "[context note] earlier results were replaced"}),
            ("tool_call", {"id": "c2", "name": "finish", "arguments": {"answer": "draft"}}),
            ("tool_result", {"id": "c2", "name": "finish", "content": "ok"}),
        ]
        for i, (kind, payload) in enumerate(evs):
            payload = {k: v for k, v in payload.items() if v is not None}
            conn.execute("INSERT INTO events VALUES (?, ?, ?)", (i, kind, json.dumps(payload)))
        conn.commit()
        conn.close()
        rows.append({"goal": "g2", "trial": t, "judge": "pending", "status": status})
    run.mkdir(exist_ok=True)
    (run / "results.jsonl").write_text("".join(json.dumps(r) + "\n" for r in rows))
    return run


def test_blind_set_hides_the_arm(tmp_path):
    run = _make_run(tmp_path, "secret-arm-run")
    out = tmp_path / "set"
    ids = blind.blind(out, [run])
    assert len(ids) == 2
    assert all(re.fullmatch(r"[a-z]{4}", i) for i in ids)
    assert sorted(p.name for p in out.iterdir()) == ids
    for path in out.rglob("*"):
        if path.is_file():
            text = path.read_text()
            for secret in (str(run), "secret-arm-run", MODEL, SYSTEM, "[context note]"):
                assert secret not in text, (secret, path)
    mapping = json.loads((tmp_path / "set-map.json").read_text())
    assert set(mapping) == set(ids)
    assert {m["trial"] for m in mapping.values()} == {1, 2}
    assert all(m["run"] == str(run) and m["goal"] == "g2" for m in mapping.values())


def test_blind_set_has_no_context_note_or_workspace_path(tmp_path):
    run = _make_run(tmp_path, "r1")
    out = tmp_path / "set"
    (bid, *_) = blind.blind(out, [run])
    answer = (out / bid / "answer.txt").read_text()
    assert "<ws>/notes.md" in answer and "<run>/x" in answer
    ev = json.loads((out / bid / "evidence.json").read_text())
    assert [e["tool"] for e in ev] == ["web_fetch"]
    assert ev[0]["arguments"] == {"url": "<ws>/a"}


def test_blind_evidence_prefers_full_content(tmp_path):
    run = _make_run(tmp_path, "r1", trials=(1,), long_result=True)
    out = tmp_path / "set"
    (bid,) = blind.blind(out, [run])
    ev = json.loads((out / bid / "evidence.json").read_text())
    assert ev[0]["result"].startswith("FULL zzz")
    assert len(ev[0]["result"]) == blind.RESULT_CAP


def test_blind_leaves_out_search_down_trials(tmp_path):
    run = _make_run(tmp_path, "r1", trials=(1, 2))
    rows = [json.loads(line) for line in (run / "results.jsonl").read_text().splitlines()]
    rows[1]["status"] = "search_down"
    (run / "results.jsonl").write_text("".join(json.dumps(r) + "\n" for r in rows))
    blind.blind(tmp_path / "set", [run])
    mapping = json.loads((tmp_path / "set-map.json").read_text())
    assert [m["trial"] for m in mapping.values()] == [1]


def test_blind_refuses_to_overwrite(tmp_path):
    run = _make_run(tmp_path, "r1")
    (tmp_path / "full").mkdir()
    (tmp_path / "full" / "x").write_text("1")
    with pytest.raises(ValueError, match="empty"):
        blind.blind(tmp_path / "full", [run])
    (tmp_path / "set-map.json").write_text("{}")
    with pytest.raises(ValueError, match="overwrite"):
        blind.blind(tmp_path / "set", [run])
    assert not (tmp_path / "set").exists()


@pytest.mark.parametrize("damage", ["missing", "not a database"])
def test_blind_writes_nothing_when_an_event_log_is_unreadable(tmp_path, damage):
    good = _make_run(tmp_path, "good", trials=(1, 2, 3))
    bad = _make_run(tmp_path, "bad", trials=(1,))
    db = bad / "trials" / "g2-t1" / "events.db"
    db.unlink()
    if damage == "not a database":
        db.write_text("garbage " * 100)
    out = tmp_path / "set"
    with pytest.raises(ValueError, match=r"g2-t1.*events\.db"):
        blind.blind(out, [good, bad])
    assert not out.exists()
    assert not blind.map_path(out).exists()


def _blind_two(tmp_path):
    runs = [_make_run(tmp_path, "r1", trials=(1,)), _make_run(tmp_path, "r2", trials=(1,))]
    blind.blind(tmp_path / "set", runs)
    return runs, tmp_path / "set-map.json", json.loads((tmp_path / "set-map.json").read_text())


def test_unblind_records_every_verdict_with_the_blind_id(tmp_path):
    runs, mpath, mapping = _blind_two(tmp_path)
    first, second = sorted(mapping)
    verdicts = {
        first: {
            "verdict": "fail",
            "reason": "item 2",
            "items": [True, False, True, True],
            "claims_supported": 3,
            "claims_total": 5,
        },
        second: {"verdict": "pass", "reason": "ok"},
    }
    vpath = tmp_path / "j-verdicts.json"
    vpath.write_text(json.dumps(verdicts))
    assert blind.unblind(vpath, mpath, "judge-a") == 2
    for bid, v in verdicts.items():
        run = next(r for r in runs if str(r) == mapping[bid]["run"])
        row = json.loads((run / "results.jsonl").read_text())
        assert row["judge"] == v["verdict"]
        stored = json.loads((run / "judge" / "g2-t1.json").read_text())
        assert stored["reason"] == f"[blind {bid}, judge-a] {v['reason']}"
        if "items" in v:
            assert row["judge_detail"] == {
                "items": v["items"],
                "claims_supported": 3,
                "claims_total": 5,
            }
        else:
            assert "judge_detail" not in row


def test_unblind_rejects_an_id_missing_from_the_map(tmp_path):
    runs, mpath, mapping = _blind_two(tmp_path)
    good = sorted(mapping)[0]
    vpath = tmp_path / "v.json"
    vpath.write_text(
        json.dumps(
            {good: {"verdict": "pass", "reason": "ok"}, "zzzz": {"verdict": "pass", "reason": "x"}}
        )
    )
    with pytest.raises(ValueError, match="zzzz"):
        blind.unblind(vpath, mpath, "j")
    for run in runs:
        assert json.loads((run / "results.jsonl").read_text())["judge"] == "pending"
        assert not (run / "judge").exists()


def test_unblind_rejects_a_bad_verdict_before_recording_any(tmp_path):
    runs, mpath, mapping = _blind_two(tmp_path)
    a, b = sorted(mapping)
    vpath = tmp_path / "v.json"
    vpath.write_text(
        json.dumps(
            {
                a: {"verdict": "pass", "reason": "ok"},
                b: {"verdict": "pass", "reason": "ok", "items": [True, False, True, True]},
            }
        )
    )
    with pytest.raises(ValueError, match="failed item"):
        blind.unblind(vpath, mpath, "j")
    for run in runs:
        assert json.loads((run / "results.jsonl").read_text())["judge"] == "pending"
