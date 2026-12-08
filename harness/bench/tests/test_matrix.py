"""Interleaved arms: order, reproducibility, skipping, run-dir compatibility, abort, sets files."""

import json
import sys
from pathlib import Path

import pytest

from labbench import runner
from labbench.matrix import load_plan, run_matrix
from labbench.runner import load_results
from labbench.stats import summary_text

# Stands in for the labmate binary: logs "<run dir> <goal> <trial>" and echoes its argv.
FAKE = (
    "#!{py}\n"
    "import json, os, sys\n"
    "from pathlib import Path\n"
    "argv = sys.argv[1:]\n"
    "tdir = Path(argv[argv.index('--store') + 1]).parent\n"
    "run_dir = tdir.parent.parent.name\n"
    "with open(os.environ['MATRIX_ORDER_LOG'], 'a') as fh:\n"
    "    fh.write(run_dir + ' ' + tdir.name + '\\n')\n"
    "if os.environ.get('MATRIX_EXIT2') == run_dir:\n"
    "    print('labmate: bad config', file=sys.stderr)\n"
    "    sys.exit(2)\n"
    "seq = os.environ.get('MATRIX_SEQ')\n"
    "if seq:\n"
    "    lines = Path(seq).read_text().splitlines()\n"
    "    if lines:\n"
    "        Path(seq).write_text('\\n'.join(lines[1:]))\n"
    "        if lines[0] != 'ok':\n"
    "            ans = 'exceeds the available context size' if lines[0] == 'overflow' else 'refused'\n"
    "            print(json.dumps({{'status': 'model_error', 'answer': ans}}))\n"
    "            sys.exit(3)\n"
    "print(json.dumps({{'status': 'done', 'answer': '', 'argv': argv}}))\n"
)

MODELS = '[m]\nprovider = "openai"\nbase_url = "http://127.0.0.1:1/v1"\n'


@pytest.fixture
def env(tmp_path, monkeypatch):
    fake = tmp_path / "labmate-fake"
    fake.write_text(FAKE.format(py=sys.executable))
    fake.chmod(0o755)
    monkeypatch.setattr(runner, "LABMATE_BIN", fake)
    monkeypatch.setattr(
        runner,
        "binary_info",
        lambda b, c: {"path": str(b), "sha256": "abc", "mtime": 1, "newer_sources": []},
    )
    log = tmp_path / "order.log"
    monkeypatch.setenv("MATRIX_ORDER_LOG", str(log))
    cfg = tmp_path / "cfg"
    (cfg / "prompts").mkdir(parents=True)
    (cfg / "models.toml").write_text(MODELS)
    (cfg / "harness.toml").write_text('tools = ["shell"]\n')
    return {"tmp": tmp_path, "log": log, "cfg": cfg}


def _plan(tmp_path: Path, text: str, name: str = "plan.toml") -> Path:
    path = tmp_path / name
    path.write_text(text)
    return path


THREE_ARMS = """
model = "m"
seed = 7
trials = 3

[[arm]]
name = "a"
goals = ["g1", "g3"]
sets = ["x.y=1"]

[[arm]]
name = "b"
goals = ["g1"]
sets = ["x.y=2"]

[[arm]]
name = "c"
goals = ["g1"]
"""


def _go(env, plan_text=THREE_ARMS, plumbing=True, **kw):
    plan = _plan(env["tmp"], plan_text)
    return run_matrix(
        plan,
        env["tmp"] / "runs",
        "2026-12-06",
        harness_config=env["cfg"],
        plumbing=plumbing,
        **kw,
    )


def _order(env) -> list[str]:
    return env["log"].read_text().splitlines()


def test_matrix_interleaves_a_shared_goal_across_arms(env):
    _go(env)
    order = _order(env)
    g1 = [line for line in order if " g1-" in line]
    assert len(g1) == 9
    # every trial number is finished by all three arms before the next one starts
    for t in (1, 2, 3):
        chunk = g1[(t - 1) * 3 : t * 3]
        assert sorted(c.split()[0] for c in chunk) == [
            "a-2026-12-06",
            "b-2026-12-06",
            "c-2026-12-06",
        ]
        assert all(c.endswith(f"-t{t}") for c in chunk)
    # the unshared goal runs back to back after the shared one
    assert order[9:] == [f"a-2026-12-06 g3-t{t}" for t in (1, 2, 3)]


def test_matrix_order_is_reproducible_from_the_seed(env, tmp_path):
    _go(env)
    first = _order(env)
    env["log"].unlink()
    (env["tmp"] / "runs2").mkdir()
    plan = _plan(env["tmp"], THREE_ARMS)
    run_matrix(plan, env["tmp"] / "runs2", "2026-12-06", harness_config=env["cfg"], plumbing=True)
    assert _order(env) == first
    other = _plan(env["tmp"], THREE_ARMS.replace("seed = 7", "seed = 8"), "other.toml")
    env["log"].unlink()
    run_matrix(other, env["tmp"] / "runs3", "2026-12-06", harness_config=env["cfg"], plumbing=True)
    orders = [
        [line.split()[0] for line in _order(env) if " g1-" in line][i : i + 3] for i in (0, 3, 6)
    ]
    first_orders = [
        [line.split()[0] for line in first if " g1-" in line][i : i + 3] for i in (0, 3, 6)
    ]
    assert orders != first_orders  # seed 8 shuffles differently from seed 7 for these trials


def test_skip_arm_leaves_no_directory(env):
    metas = _go(env, skip_arms=["b"])
    runs = env["tmp"] / "runs"
    assert sorted(p.name for p in runs.iterdir()) == ["a-2026-12-06", "c-2026-12-06"]
    assert sorted(metas) == ["a", "c"]
    assert json.loads((runs / "a-2026-12-06" / "meta.json").read_text())["matrix"]["arms"] == [
        "a",
        "c",
    ]


def test_skip_arm_errors(env):
    with pytest.raises(ValueError, match="not an arm"):
        _go(env, skip_arms=["nope"])
    with pytest.raises(ValueError, match="every arm"):
        _go(env, skip_arms=["a", "b", "c"])
    assert not (env["tmp"] / "runs").exists()


def test_matrix_arm_dirs_summarize_like_plain_runs(env):
    _go(env, plumbing=False)
    runs = env["tmp"] / "runs"
    for name in ("a", "b", "c"):
        out = runs / f"{name}-2026-12-06"
        meta = json.loads((out / "meta.json").read_text())
        assert meta["run_id"] == f"{name}-2026-12-06" and meta["model"] == "m"
        assert meta["matrix"] == {
            "plan": str(env["tmp"] / "plan.toml"),
            "seed": 7,
            "arms": ["a", "b", "c"],
        }
        assert meta["end"] is not None and meta["aborted"] is None
        assert (out / "config" / "models.toml").is_file()
        assert len(load_results(out)) == (6 if name == "a" else 3)
    text = summary_text([runs / "a-2026-12-06", runs / "b-2026-12-06"])
    assert "g1" in text and "ABORTED" not in text
    argv = load_results(runs / "a-2026-12-06")[0]["harness"]["argv"]
    assert [argv[i + 1] for i, a in enumerate(argv) if a == "--set"] == ["x.y=1"]


def test_exit_2_in_one_arm_aborts_every_arm(env, monkeypatch):
    monkeypatch.setenv("MATRIX_EXIT2", "c-2026-12-06")
    with pytest.raises(ValueError, match="exit 2"):
        _go(env)
    runs = env["tmp"] / "runs"
    metas = [json.loads((d / "meta.json").read_text()) for d in sorted(runs.iterdir())]
    assert 1 <= len(metas) <= 3
    reasons = {m["aborted"] for m in metas}
    assert len(reasons) == 1 and "arm c: g1 trial 1 exit 2" in reasons.pop()
    assert all(m["end"] is not None for m in metas)
    assert len(_order(env)) <= 3  # nothing ran after the failing trial


def test_an_unexpected_crash_is_recorded_in_every_opened_arm(env, monkeypatch):
    from labbench import matrix

    real = matrix.run_one
    calls = []

    def crash_on_third(*args, **kwargs):
        calls.append(args[1:3])
        if len(calls) == 3:
            raise RuntimeError("boom")
        return real(*args, **kwargs)

    monkeypatch.setattr(matrix, "run_one", crash_on_third)
    with pytest.raises(RuntimeError, match="boom"):
        _go(env)
    runs = env["tmp"] / "runs"
    metas = [json.loads((d / "meta.json").read_text()) for d in sorted(runs.iterdir())]
    assert len(metas) == 3  # g1 trial 1 opens all three arms before the third call
    assert all(m["aborted"] == "crashed: RuntimeError('boom')" for m in metas)
    assert all(m["end"] is not None for m in metas)


def test_arms_never_started_get_no_directory(env, monkeypatch):
    monkeypatch.setenv("MATRIX_EXIT2", "a-2026-12-06")
    plan = """
model = "m"
trials = 2
[[arm]]
name = "a"
goals = ["g1"]
[[arm]]
name = "late"
goals = ["g3"]
"""
    with pytest.raises(ValueError, match="exit 2"):
        _go(env, plan)
    assert [p.name for p in (env["tmp"] / "runs").iterdir()] == ["a-2026-12-06"]


def test_sets_file_lines_become_sets(env):
    (env["tmp"] / "sub").mkdir()
    (env["tmp"] / "sub" / "base.sets").write_text(
        "# baseline\n\ncontext.enabled=false\n  g.x=1  \n"
    )
    plan = _plan(
        env["tmp"],
        'model = "m"\ntrials = 1\n[[arm]]\nname = "s"\ngoals = ["g1"]\n'
        'sets_file = "base.sets"\nsets = ["z=3"]\n',
        "sub/plan.toml",
    )
    run_matrix(plan, env["tmp"] / "runs", "2026-12-06", harness_config=env["cfg"], plumbing=True)
    meta = json.loads((env["tmp"] / "runs" / "s-2026-12-06" / "meta.json").read_text())
    assert meta["sets"] == ["context.enabled=false", "g.x=1", "z=3"]


@pytest.mark.parametrize(
    "text,match",
    [
        ('[[arm]]\nname = "a"\ngoals = ["g1"]\n', "model"),
        (
            'model = "m"\n[[arm]]\nname = "a"\ngoals = ["g1"]\n[[arm]]\nname = "a"\ngoals = ["g1"]\n',
            "duplicate",
        ),
        ('model = "m"\n[[arm]]\nname = "a"\ngoals = ["zz"]\n', "unknown goal"),
        ('model = "m"\ntrials = 0\n[[arm]]\nname = "a"\ngoals = ["g1"]\n', "trials"),
        ('model = "m"\n[[arm]]\nname = "../a"\ngoals = ["g1"]\n', "arm name"),
    ],
)
def test_bad_plans_are_rejected_before_anything_runs(env, text, match):
    plan = _plan(env["tmp"], text)
    with pytest.raises(ValueError, match=match):
        load_plan(plan)
    with pytest.raises(ValueError, match=match):
        run_matrix(plan, env["tmp"] / "runs", "2026-12-06", harness_config=env["cfg"])
    assert not (env["tmp"] / "runs").exists()


def test_a_busy_arm_directory_stops_the_matrix_before_any_arm_opens(env):
    busy = env["tmp"] / "runs" / "c-2026-12-06"
    busy.mkdir(parents=True)
    (busy / "x").write_text("")
    with pytest.raises(ValueError, match="non-empty"):
        _go(env)
    assert sorted(p.name for p in (env["tmp"] / "runs").iterdir()) == ["c-2026-12-06"]


def test_run_py_matrix_subcommand(env, capsys):
    from run import main

    plan = _plan(env["tmp"], THREE_ARMS.replace("trials = 3", "trials = 1"))
    code = main(
        [
            "matrix",
            str(plan),
            "--runs-dir",
            str(env["tmp"] / "runs"),
            "--date",
            "2026-12-06",
            "--harness-config",
            str(env["cfg"]),
            "--skip-arm",
            "c",
        ]
    )
    assert code == 0
    assert sorted(p.name for p in (env["tmp"] / "runs").iterdir()) == [
        "a-2026-12-06",
        "b-2026-12-06",
    ]
    assert (
        main(
            [
                "matrix",
                str(plan),
                "--runs-dir",
                str(env["tmp"]),
                "--date",
                "2026-12-06",
                "--skip-arm",
                "q",
            ]
        )
        == 2
    )


def _seq(env, monkeypatch, kinds):
    path = env["tmp"] / "seq"
    path.write_text("\n".join(kinds))
    monkeypatch.setenv("MATRIX_SEQ", str(path))


def test_three_model_errors_across_arms_abort_every_opened_arm(env, monkeypatch, capsys):
    _seq(env, monkeypatch, ["err"] * 20)
    metas = _go(env)
    assert len(_order(env)) == 3  # trial 1 of g1 in all three arms, then stop
    assert len({m["aborted"] for m in metas.values()}) == 1
    assert "3 consecutive" in metas["a"]["aborted"]
    assert all(m["end"] is not None for m in metas.values())
    assert "3 consecutive" in capsys.readouterr().err
    for name in ("a", "b", "c"):
        saved = json.loads((env["tmp"] / "runs" / f"{name}-2026-12-06" / "meta.json").read_text())
        assert saved["aborted"] == metas["a"]["aborted"]


def test_model_error_abort_leaves_unstarted_arms_without_a_directory(env, monkeypatch):
    _seq(env, monkeypatch, ["err"] * 20)
    plan = """
model = "m"
trials = 5
[[arm]]
name = "a"
goals = ["g1"]
[[arm]]
name = "late"
goals = ["g3"]
"""
    metas = _go(env, plan)
    assert list(metas) == ["a"] and "3 consecutive" in metas["a"]["aborted"]
    assert [p.name for p in (env["tmp"] / "runs").iterdir()] == ["a-2026-12-06"]


def test_context_overflow_does_not_count_toward_the_matrix_streak(env, monkeypatch):
    _seq(env, monkeypatch, ["err", "err", "overflow", "err", "ok"])
    plan = 'model = "m"\ntrials = 5\n[[arm]]\nname = "a"\ngoals = ["g1"]\n'
    metas = _go(env, plan)
    assert metas["a"]["aborted"] is None
    assert len(load_results(env["tmp"] / "runs" / "a-2026-12-06")) == 5


def test_search_down_rows_do_not_count_or_reset_the_streak(env, monkeypatch):
    _seq(env, monkeypatch, ["err"] * 20)
    calls = iter([True, True, False, True, True])  # the first is the run-open canary
    monkeypatch.setattr(
        runner, "canary", lambda url: {"ok": next(calls), "attempts": 1, "results": 0, "error": "x"}
    )
    plan = 'model = "m"\ntrials = 6\n[[arm]]\nname = "a"\ngoals = ["g2"]\n'
    metas = _go(env, plan)
    rows = load_results(env["tmp"] / "runs" / "a-2026-12-06")
    assert [r["status"] for r in rows] == [
        "model_error",
        "search_down",
        "model_error",
        "model_error",
    ]
    assert "3 consecutive" in metas["a"]["aborted"]


def test_run_py_matrix_exits_1_on_a_model_error_abort(env, monkeypatch, capsys):
    from run import main

    _seq(env, monkeypatch, ["err"] * 20)
    plan = _plan(env["tmp"], THREE_ARMS)
    code = main(
        [
            "matrix",
            str(plan),
            "--runs-dir",
            str(env["tmp"] / "runs"),
            "--date",
            "2026-12-06",
            "--harness-config",
            str(env["cfg"]),
        ]
    )
    assert code == 1
    assert "ABORTED" in capsys.readouterr().out


def test_s35_plan_loads():
    plan = load_plan(Path(__file__).resolve().parents[1] / "plans" / "s35-e1.toml")
    assert plan.trials == 6 and plan.model == "qwen38-27b" and plan.seed == 3
    assert [a.name for a in plan.arms] == ["s35-qwen-keep", "s35-qwen-keep-band"]
    assert plan.arms[0].sets == []
    assert "context.compact_at=0.85" in plan.arms[1].sets
    assert "context.compact_to=0.55" in plan.arms[1].sets
