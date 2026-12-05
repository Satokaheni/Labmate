#!/usr/bin/env python3
"""Stand-in for `labmate run` that honours the harness contract without a model.

Usage: stub_harness.py --mode {good,idle,hang,dirty,exit2,model_error} run "<goal>"
       --workspace DIR --model NAME --store PATH [--deadline-s N] --json

Every call records its arguments in stub_argv.json next to the store.

Modes:
  good   apply the known-good fix for the goal (g1, g3, g4, g5) or answer with URLs (g2)
  idle   do nothing and report done
  hang   record pids in stub_state.json, spawn a child, then sleep forever
  dirty  write junk.txt into the workspace (records whether it existed at start)
  exit2  print a usage-style error on stderr and exit 2 (like a bad model name)
  model_error  report status model_error and exit 3 (like a dropped tunnel)
"""

import argparse
import json
import subprocess
import sys
import time
from pathlib import Path

FIXED = {
    "ab_buggy.py": "def average(nums):\n    return sum(nums) / len(nums)\n",
    "ab_factorial.py": (
        "def factorial(n):\n"
        "    result = 1\n"
        "    for i in range(1, n + 1):\n"
        "        result *= i\n"
        "    return result\n"
    ),
    "ab_multi.py": (
        "def normalize(xs):\n"
        "    if not xs:\n"
        "        return []\n"
        "    total = sum(xs)\n"
        "    return [x / total for x in xs]\n"
    ),
    "skeleton.tex": (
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
    ),
}
G2_ANSWER = (
    "Common approaches are inter-rater agreement with humans "
    "(https://en.wikipedia.org/wiki/Inter-rater_reliability) and position-bias checks "
    "(https://arxiv.org/abs/2306.05685). For an empathy-rating judge, use human agreement "
    "because it measures validity directly."
)
# Substring of the goal prompt -> goal id. Order matters only if prompts overlap (they don't).
GOAL_NEEDLES = [
    ("ab_buggy.py", "g1"),
    ("LLM-as-a-judge", "g2"),
    ("skeleton.tex", "g3"),
    ("ab_factorial.py", "g4"),
    ("ab_multi.py", "g5"),
]
TARGET_FILE = {
    "g1": "ab_buggy.py",
    "g3": "skeleton.tex",
    "g4": "ab_factorial.py",
    "g5": "ab_multi.py",
}


def goal_id(prompt: str) -> str | None:
    for needle, goal in GOAL_NEEDLES:
        if needle in prompt:
            return goal
    return None


def apply_good(prompt: str, ws: Path) -> str:
    goal = goal_id(prompt)
    if goal == "g2":
        return G2_ANSWER
    if goal in TARGET_FILE:
        name = TARGET_FILE[goal]
        (ws / name).write_text(FIXED[name])
    return ""


def hang(trial_dir: Path) -> None:
    child = subprocess.Popen([sys.executable, "-c", "import time; time.sleep(600)"])
    state = {"pids": {"stub": _own_pid(), "child": child.pid}}
    (trial_dir / "stub_state.json").write_text(json.dumps(state))
    time.sleep(600)


def _own_pid() -> int:
    import os

    return os.getpid()


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="stub_harness")
    parser.add_argument(
        "--mode", choices=["good", "idle", "hang", "dirty", "exit2", "model_error"], required=True
    )
    sub = parser.add_subparsers(dest="command", required=True)
    run = sub.add_parser("run")
    run.add_argument("goal")
    run.add_argument("--workspace", type=Path, required=True)
    run.add_argument("--model", required=True)
    run.add_argument("--store", type=Path, required=True)
    run.add_argument("--deadline-s", type=int, default=None)
    run.add_argument("--json", action="store_true")
    args = parser.parse_args(argv)

    t0 = time.monotonic()
    ws: Path = args.workspace
    trial_dir: Path = args.store.parent
    ws.mkdir(parents=True, exist_ok=True)
    args.store.touch()
    argv_record = {
        "argv": sys.argv[1:] if argv is None else argv,
        "goal": args.goal,
        "workspace": str(args.workspace),
        "deadline_s": args.deadline_s,
    }
    (trial_dir / "stub_argv.json").write_text(json.dumps(argv_record))

    if args.mode == "exit2":
        print("labmate: unknown model 'stub' (models.toml defines: qwen38-27b)", file=sys.stderr)
        return 2

    if args.mode == "hang":
        hang(trial_dir)

    answer = ""
    if args.mode == "dirty":
        junk = ws / "junk.txt"
        state = {"junk_existed_at_start": junk.exists()}
        (trial_dir / "stub_state.json").write_text(json.dumps(state))
        junk.write_text("junk")
    elif args.mode == "good":
        answer = apply_good(args.goal, ws)

    result = {
        "status": "model_error" if args.mode == "model_error" else "done",
        "answer": answer,
        "session_id": f"stub-{_own_pid()}",
        "elapsed_s": round(time.monotonic() - t0, 3),
        "model_calls": 0 if args.mode == "idle" else 1,
        "tool_calls": 0 if args.mode == "idle" else 1,
        "failed_tool_calls": 0,
        "usage": {"prompt": 0, "completion": 0, "cached": 0, "reasoning": 0},
    }
    print(json.dumps(result))
    return 3 if args.mode == "model_error" else 0


if __name__ == "__main__":
    sys.exit(main())
