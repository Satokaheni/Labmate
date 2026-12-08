"""Re-read churn measures, from synthetic events.db files."""

import json
import sqlite3
from pathlib import Path

from labbench.churn import STUB, churn_text, trial_churn
from run import main

BRIEF = "E1_TASK.md"


def _read(cid: str, path: str) -> dict:
    return {"id": cid, "name": "read_file", "arguments": json.dumps({"path": path})}


def _edit(cid: str, path: str = "x.rs") -> dict:
    return {"id": cid, "name": "edit_file", "arguments": json.dumps({"path": path})}


def _asst(*calls: dict) -> dict:
    return {"Assistant": {"text": "", "tool_calls": list(calls)}}


def _res(cid: str, stub: bool = False) -> dict:
    content = STUB + " read_file result]" if stub else "1 | fn a() {}"
    return {"ToolResult": {"call_id": cid, "content": content, "is_error": False}}


def _note(*paths: str) -> dict:
    text = "\n".join(f"[kept file: {p}, 3 lines]\n1 | x\n2 | y\n3 | z" for p in paths)
    return {"User": {"text": "context note\n" + text}}


def _step(events: list, messages: list, *calls: dict, prompt: int = 0) -> None:
    """One model turn: the request it saw, its response, then its tool calls."""
    events.append(("model_request", {"messages": messages, "tools": []}))
    events.append(("model_response", {"usage": {"prompt": prompt}}))
    for call in calls:
        events.append(("tool_call", call))


def _db(trial: Path, events: list, status: str | None = None) -> Path:
    trial.mkdir(parents=True, exist_ok=True)
    conn = sqlite3.connect(trial / "events.db")
    conn.execute("CREATE TABLE events(seq INTEGER PRIMARY KEY, kind TEXT, payload TEXT)")
    for i, (kind, payload) in enumerate(events):
        conn.execute("INSERT INTO events VALUES (?, ?, ?)", (i, kind, json.dumps(payload)))
    if status:
        conn.execute("CREATE TABLE sessions(id TEXT, status TEXT)")
        conn.execute("INSERT INTO sessions VALUES ('s', ?)", (status,))
    conn.commit()
    conn.close()
    return trial


def test_reread_after_mask_is_counted(tmp_path):
    ev: list = []
    _step(ev, [{"User": {"text": "go"}}], _read("c1", "a.rs"))
    _step(
        ev,
        [{"User": {"text": "go"}}, _asst(_read("c1", "a.rs")), _res("c1", stub=True)],
        _read("c2", "a.rs"),
    )
    c = trial_churn(_db(tmp_path / "t", ev))
    assert c["reads"] == 2 and c["rereads_after_mask"] == 1 and c["kept_rereads"] == 0


def test_read_while_live_is_not_a_reread_after_mask(tmp_path):
    ev: list = []
    _step(ev, [{"User": {"text": "go"}}], _read("c1", "a.rs"))
    _step(ev, [_asst(_read("c1", "a.rs")), _res("c1")], _read("c2", "a.rs"))
    assert trial_churn(_db(tmp_path / "t", ev))["rereads_after_mask"] == 0


def test_read_while_note_holds_the_file_is_a_kept_reread(tmp_path):
    ev: list = []
    _step(ev, [{"User": {"text": "go"}}], _read("c1", "a.rs"))
    _step(
        ev, [_note("a.rs"), _asst(_read("c1", "a.rs")), _res("c1", stub=True)], _read("c2", "a.rs")
    )
    c = trial_churn(_db(tmp_path / "t", ev))
    assert c["kept_rereads"] == 1 and c["rereads_after_mask"] == 0


def test_absolute_and_relative_paths_are_one_file(tmp_path, monkeypatch):
    monkeypatch.chdir(tmp_path)
    ev: list = []
    ws = tmp_path / "t" / "ws"
    _step(ev, [], _read("c1", f"{ws}/a.rs"))
    _step(ev, [], _read("c2", "a.rs"))
    c = trial_churn(_db(Path("t"), ev))  # trial dir given relative
    assert c["distinct_files"] == 1 and c["rereads_after_mask"] == 1


def test_edit_with_brief_out_of_view_is_counted(tmp_path):
    ev: list = []
    stubbed = [_asst(_read("b", BRIEF)), _res("b", stub=True)]
    _step(ev, stubbed, _edit("e1"))
    _step(ev, [_note(BRIEF), *stubbed], _edit("e2"))
    _step(ev, [_asst(_read("b", BRIEF)), _res("b")], _edit("e3"))
    c = trial_churn(_db(tmp_path / "t", ev))
    assert c["edits"] == 3 and c["edits_brief_out_of_view"] == 1


def test_passes_summaries_and_prompt_peaks(tmp_path):
    ev: list = []
    _step(ev, [], prompt=10)
    ev.append(("compaction", {"stage": "trim", "applied": True}))
    ev.append(("compaction", {"stage": "trim", "applied": False}))
    ev.append(("compaction", {"stage": "summary", "applied": True}))
    ev.append(("compaction", {"stage": "summary", "applied": False}))
    _step(ev, [], prompt=30)
    c = trial_churn(_db(tmp_path / "t", ev, status="done"))
    assert (c["passes"], c["summaries"], c["peak_prompt"], c["total_prompt"]) == (2, 1, 30, 40)
    assert c["status"] == "done"


def _run_dir(tmp_path: Path, trials: dict[int, bool]) -> Path:
    """A run dir with one trial per key; the value says whether it has a result row."""
    run = tmp_path / "arm-2026-12-07"
    rows = []
    for n, has_result in trials.items():
        ev: list = []
        for i in range(n):
            _step(ev, [], _read(f"c{i}", f"f{i}.rs"))
        _db(run / "trials" / f"e1-t{n}", ev)
        if has_result:
            rows.append({"goal": "e1", "trial": n})
    run.mkdir(exist_ok=True)
    (run / "results.jsonl").write_text("".join(json.dumps(r) + "\n" for r in rows))
    return run


def test_churn_cli_prints_a_median_line_per_arm(tmp_path, capsys):
    run = _run_dir(tmp_path, {1: True})
    assert main(["churn", str(run)]) == 0
    lines = capsys.readouterr().out.strip().splitlines()
    assert len(lines) == 2 and "e1-t1" in lines[0] and "median" in lines[1]


def test_trial_without_a_result_row_is_flagged_and_left_out_of_the_median(tmp_path):
    run = _run_dir(tmp_path, {1: True, 3: True, 7: False})
    lines = churn_text([run], goal="e1").strip().splitlines()
    assert len(lines) == 4
    assert lines[2].endswith("(no result)") and "e1-t7" in lines[2]
    assert "median over 2 trials" in lines[3] and "reads=2.0 " in lines[3]
