# 006: What counts as "verified"

Date: 2026-12-05

## Question

After a code edit, what counts as verified before `finish` is allowed?

## Options

- **Test tool or real run.** A passing `run_tests`, or a `shell` command that runs a test runner, or an interpreter on a command naming an edited file, exiting 0. Trade-off: exit 0 on an ad-hoc snippet proves the code ran, not that it is right.
- **Test tool only.** Only a passing `run_tests`. Strictest, but it would refuse all 15 S1 code trials, and the g1 and g5 workspaces have no tests.

S1 evidence: in all 15 Qwen code trials (g1, g4, g5) the model ran a `shell` command after its last edit that named the edited file and exited 0. g1 and g5 used ad-hoc `python3` snippets. g4 ran pytest or unittest through `shell`. No trial claimed a check it had not run.

Under the rule as built, 13 of the 15 S1 code trials qualify. g4-t2 and g4-t3 piped pytest into `tail`, so the exit code they saw was `tail`'s.

## Pick

"Test tool or real run (Recommended)", by Zach, 2026-12-05.

An independent subagent (Fable 5.2, which never saw the controller's pick) formed its own view first. It chose "test tool only" with one tightening: the shell command must actually execute something, an interpreter or a test runner, so `cat file.py` does not count. That tightening is in the build.

Its counter-argument: exit 0 on an ad-hoc snippet proves the code ran, not that it is right. A weak model can pass with `python3 -c "import ab_buggy"`. Only "test tool only" demands real assertions.

Built (tasks 2 and 4, plus controller rulings):
- the file name or stem must match as a whole word, not a substring;
- only the last statement of the command is judged (the exit code of a `;` or newline list is its last statement's), and a pipe, `||` or background `&` after the runner means its exit code proves nothing; a line ending in `&&`, `||` or `|` continues onto the next line, and `#` comments are ignored;
- `bash` and `sh` count only as a command word;
- a workspace epoch is used by the loop guard;
- `max_refusals` is 2, then an honest `blocked` ending.

## Measurement

S2 run, 2026-12-05 (runs `s2-qwen-on`, `s2-gemma-off` and `s2-gemma-on` at 9e4afd3; one RTX A6000; 5 trials per goal).

- **Qwen3.8-27B, guards on:** 0 verification refusals in the 15 code trials (g1, g4, g5). 13 of 15 passed. The two g1 misses were scope creep: it also fixed the three sibling files, which each carry a `# bug:` comment. Verification played no part. S1 was 15/15, and the intervals overlap.
- **Gemma 4 26B-A4B:**
  - Guards off: 15/15.
  - Guards on: 15/15, with 1 verification refusal. In g1-t1 its last edit was a no-op `edit_file` (old and new text identical) after a passing run. The guard refused, Gemma ran its script again, and finished.
- **No code trial ended `blocked`** in any arm.

Reading: at n=5 the guard changes no pass rate on either model. It cost one extra turn in 30 guarded code trials.

What the run showed about the rule:
- In g1-t1, Gemma's ad-hoc test script caught `AssertionError`, printed "Test failed" and still exited 0. Under this rule such a run counts as verified: had Gemma finished after either of its two failing runs, the guard would have allowed it. The run that finally counted did pass. This confirms the independent view's counter-argument: exit 0 proves the code ran, not that it is right.
- A no-op edit counts as an edit.

Both are S3 questions.
