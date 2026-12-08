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


def _stub(cid: str, name: str, args: str, n: int) -> dict:
    text = f"{STUB} {name}({args}) returned {n} chars; call it again if you need it]"
    return {"ToolResult": {"call_id": cid, "content": text, "is_error": False}}


def _trim(masked: int = 1, **extra) -> tuple[str, dict]:
    return ("compaction", {"stage": "trim", "masked_results": masked, "masked_args": 0, **extra})


def _ok(cid: str, name: str, is_error: bool = False) -> tuple[str, dict]:
    return ("tool_result", {"id": cid, "name": name, "is_error": is_error})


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
    assert c["reads"] == 2 and c["rereads_after_mask"] == 1 and c["kept_rereads_current"] == 0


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
    assert c["kept_rereads_current"] == 1 and c["kept_rereads_stale"] == 0
    assert c["rereads_after_mask"] == 0


def test_absolute_and_relative_paths_are_one_file(tmp_path, monkeypatch):
    monkeypatch.chdir(tmp_path)
    ev: list = []
    ws = tmp_path / "t" / "ws"
    _step(ev, [], _read("c1", f"{ws}/a.rs"))
    _step(ev, [], _read("c2", "a.rs"))
    c = trial_churn(_db(Path("t"), ev))  # trial dir given relative
    assert c["distinct_files"] == 1 and c["rereads_after_summary"] == 1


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
    ev.append(_trim())
    ev.append(_trim(masked=0))
    ev.append(("compaction", {"stage": "summary", "applied": True}))
    ev.append(("compaction", {"stage": "summary", "applied": False}))
    _step(ev, [], prompt=30)
    c = trial_churn(_db(tmp_path / "t", ev, status="done"))
    assert (c["passes"], c["note_only_passes"]) == (1, 1)
    assert (c["summaries"], c["peak_prompt"], c["total_prompt"]) == (1, 30, 40)
    assert c["status"] == "done"


def test_a_pass_that_masked_nothing_is_a_note_only_pass(tmp_path):
    ev: list = [_trim(masked=2), _trim(masked=0), _trim(masked=0), _trim(masked=0, masked_args=3)]
    ev.append(("compaction", {"stage": "overflow", "masked_results": 1}))
    c = trial_churn(_db(tmp_path / "t", ev))
    assert (c["passes"], c["note_only_passes"], c["overflows"]) == (2, 2, 1)


def test_passes_above_target_counts_masking_passes_that_end_over_it(tmp_path):
    ev: list = [
        _trim(estimate_after=5000, target=4500),  # over
        _trim(estimate_after=4500, target=4500),  # at target
        _trim(estimate_after=9000),  # no target: an old trace
        _trim(masked=0, estimate_after=9000, target=4500),  # masked nothing
    ]
    assert trial_churn(_db(tmp_path / "t", ev))["passes_above_target"] == 1


def test_kept_reread_is_current_until_a_successful_edit_then_stale(tmp_path):
    ev: list = []
    held = [_note("a.rs"), _asst(_read("c0", "a.rs")), _res("c0", stub=True)]
    ev.append(_trim())
    _step(ev, held, _read("c1", "a.rs"))  # note holds it, no edit yet: current
    _step(ev, held, _edit("e1", "a.rs"))
    ev.append(_ok("e1", "edit_file", is_error=True))
    _step(ev, held, _read("c2", "a.rs"))  # the edit failed: still current
    _step(ev, held, _edit("e2", "a.rs"))
    ev.append(_ok("e2", "edit_file"))
    _step(ev, held, _read("c3", "a.rs"))  # edited since the note: stale
    ev.append(_trim())  # a new note holds the edited text
    _step(ev, held, _read("c4", "a.rs"))
    c = trial_churn(_db(tmp_path / "t", ev))
    assert (c["kept_rereads_current"], c["kept_rereads_stale"]) == (3, 1)


def test_an_applied_summary_places_a_note_too(tmp_path):
    ev: list = []
    held = [_note("a.rs")]
    ev.append(("compaction", {"stage": "summary", "applied": True}))
    _step(ev, held, _edit("e1", "a.rs"))
    ev.append(_ok("e1", "write_file"))
    _step(ev, held, _read("c1", "a.rs"))
    ev.append(("compaction", {"stage": "summary", "applied": True}))
    _step(ev, held, _read("c2", "a.rs"))
    c = trial_churn(_db(tmp_path / "t", ev))
    assert (c["kept_rereads_current"], c["kept_rereads_stale"]) == (1, 1)


def test_reread_after_a_summary_is_not_a_reread_after_mask(tmp_path):
    ev: list = []
    _step(ev, [], _read("c1", "a.rs"))
    ev.append(("compaction", {"stage": "summary", "applied": True}))
    # The summary removed the read from the request altogether: no result, live or stubbed.
    _step(ev, [{"User": {"text": "goal"}}], _read("c2", "a.rs"))
    c = trial_churn(_db(tmp_path / "t", ev))
    assert (c["rereads_after_summary"], c["rereads_after_mask"]) == (1, 0)


def test_masked_chars_are_summed_by_kind_over_the_newly_stubbed_results(tmp_path):
    ev: list = []
    _step(ev, [{"User": {"text": "go"}}], _read("k", "brief.md"))
    ev.append(_trim())
    old = [
        _note("brief.md"),
        _asst(_read("k", "brief.md"), _read("r", "src/a.rs"), {"id": "s", "name": "shell"}),
        _stub("k", "read_file", "brief.md", 800),
        _stub("r", "read_file", "src/a.rs", 500),
        _stub("s", "shell", "{}", 300),
    ]
    _step(ev, old)
    ev.append(_trim())
    # A later pass stubs one more other result; the three above are not counted again.
    more = old + [_asst({"id": "t", "name": "grep"}), _stub("t", "grep", "{}", 40)]
    _step(ev, more)
    c = trial_churn(_db(tmp_path / "t", ev))
    assert (c["masked_chars_kept"], c["masked_chars_reads"], c["masked_chars_other"]) == (
        800,
        500,
        340,
    )


def test_a_summary_request_after_a_trim_does_not_hide_the_new_stubs(tmp_path):
    ev: list = []
    _step(ev, [_asst(_read("k", "b.md"))], prompt=1)
    ev.append(_trim())
    # The summary call is asked about the untrimmed history: no new stubs in it.
    ev.append(("model_request", {"messages": [], "tools": [], "purpose": "summary"}))
    stubbed = [_asst(_read("k", "b.md")), _stub("k", "read_file", "b.md", 700)]
    _step(ev, stubbed)
    c = trial_churn(_db(tmp_path / "t", ev))
    assert c["masked_chars_reads"] == 700


def test_the_goal_workspace_is_stripped_before_trial_dir_ws(tmp_path):
    ev: list = [("goal", {"goal": "x", "workspace": "/elsewhere/ws"})]
    _step(ev, [], _read("c1", "/elsewhere/ws/a.rs"))
    _step(ev, [], _read("c2", "a.rs"))
    c = trial_churn(_db(tmp_path / "t", ev))
    assert c["distinct_files"] == 1 and c["rereads_after_summary"] + c["rereads_after_mask"] == 1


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
