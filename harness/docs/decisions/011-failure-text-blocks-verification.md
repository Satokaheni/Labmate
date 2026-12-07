# 011: Failure text stops a shell run from verifying

Date: 2026-12-06

## Question

Under S2's rule (decision 006), a code edit is verified by a passing `run_tests`, or by a `shell` run of a test runner or of the edited code that exits 0. In S2's Gemma g1-t1, an ad-hoc script caught `AssertionError`, printed "Test failed" and exited 0. Under that rule the run counted as verified. What should count?

## Options

- **A. Only `run_tests` verifies.** g1 and g5 have no tests, so their shell checks could never count.
- **B. Exit 0 and no failure text.** A shell run counts only if it exits 0 and its output matches none of a short, configurable list of failure markers.
- **C. Keep the S2 rule** and record the gap.
- **D. A prompt rule:** ad-hoc checks must exit non-zero when they fail. Alone or with B.

## What the three harnesses do

The harness study: Sonnet 5.5 read the DeepSeek harness and prime-agent, and a docs reader covered Claude Code from its public docs.

- **DeepSeek harness:** nothing blocks the end of a turn. `bash` reports a non-zero exit as `[exit code: N]` text (`shell/tool-bash/README.md:57, 92`). Its one prompt rule says to check that marker on every result (`shell/tool-bash/src/index.ts:294`). Nothing reads the output text.
- **prime-agent:** no check by default. Autonomous mode's opt-in gates are user-supplied shell commands, judged on exit code alone (`autonomous/gates.rs:86-134`).
- **Claude Code:** no built-in gate. An opt-in Stop hook blocks on exit code 2 only, and is overridden after eight blocks in a row with no tool call between (https://code.claude.com/docs/en/hooks.md). The docs advise asking for "evidence: the command it ran and its output" (https://code.claude.com/docs/en/best-practices.md).

All three treat the exit code as the contract, and none would have caught Gemma's run. B goes further than any of them.

## Pick

"lets try the exit 0 option and if it fails we will do the same, prompt rule", by Zach, 2026-12-06: B now, and D as a prompt rule if B fails. The controller picked B both before and after the harness study.

The first independent view (Fable 5.2, before the study, blind to the controller's pick) chose B, with the "exit non-zero" advice in the refusal message rather than the system prompt, so D is given only when needed. Markers should be narrow, and every match logged so the false-refusal rate is measured. Its counter-argument:
- one observation in 30 guarded trials, and it changed no outcome;
- a denylist misses `print("FAIL: got 3")`;
- it can refuse a correct run that prints an expected exception, pushing a weak model toward `blocked`.

The second independent view (Opus 5.5, after the study, also blind) chose B plus D:
- markers: a Python traceback, "tests failed", pytest's "N failed", cargo's `test result: FAILED`, and `panicked at`;
- a bare `AssertionError` is left out, because an edge-case check prints it on purpose;
- the refusal quotes the matched line, and every hit is logged;
- D: a prompt line asking for bare `assert` and no try/except, so a failing check exits non-zero.

Its counter-argument: no working harness reads output text, so markers are a heuristic. A false hit costs a turn, and past `max_refusals` (2) a correct run ends `blocked`. A check that prints "wrong result" still gets through.

Built (Task 3, plus controller rulings):
- `guards.failure_markers` in `harness.toml`, six regexes from the second view: `Traceback \(most recent call last\)`, `(?i)\b\d* ?tests? failed\b`, `(?m)^FAILED\b`, `(?i)\b\d+ failed\b`, `test result: FAILED`, `panicked at`.
- A match starting with `0 ` is ignored, so "0 failed" passes.
- Markers apply only to a `shell` run that would otherwise verify, and are checked on the full output. `run_tests` isn't marker-checked: it parses the results.
- Each hit logs a guard event (`verification`, `marker`, the matched line), so S3 can count false refusals.
- When `finish` is refused and the last check was rejected by a marker, the refusal quotes it: `Your last check of <files> exited 0 but printed: "<line>". A check must exit non-zero when it fails. Fix the code, or make the check fail loudly, then run it again.` This is the first view's advice, given only when needed.
- `guards.failure_markers = []` restores S2's exit-0 rule.
- Not switchable, because it fixes a bug: a no-op edit (identical old and new text, or a write of the content already there) no longer counts as an edit. In S2's Gemma g1-t1, a no-op edit reset verification.

## What "it fails" means

Fixed before the run, so S3 decides it. The rule fails if either of these shows up in a trace:
- a correct check is refused because of a failure marker (a false refusal);
- a check that failed exits 0, prints failure text that isn't on the list, and counts as verified.

## Fallback

If the rule fails, `prompts/fail_loudly.md` goes into `prompt_rules`, per Zach's pick. It ships switched off, and reads:

> When you check code with your own script, let failures fail: use bare assert statements and do not catch the exceptions they raise, so a failing check exits non-zero.

To try it on one run: `--set "prompt_rules=['prompts/cite_sources.md', 'prompts/fail_loudly.md']"`.

## Measurement

S3 run, 2026-12-06 (arms `s3-qwen-on` and `s3-gemma-on`, markers on, at 7a46574).

- **One marker hit in the whole run, a true catch:** Gemma g1-t1. Its own test script printed "Tests failed!" and exited 0 before any fix, the S2 pattern of decision 006. The guard refused `finish`; Gemma ran pytest, fixed the bug and verified. Gemma's g1 went 5/5.
- **No false refusal:** no correct check was refused on a marker.
- **Nothing got through:** no failing check that exited 0 counted as verified.
- No Qwen code trial was refused by verification.

"It fails" is not met on either count, so the fallback prompt rule (`prompts/fail_loudly.md`) stays off.

Reading: with one hit, the run shows the markers catch the pattern they were built for and have not misfired. It cannot say how often other failure text, such as `print("FAIL: got 3")`, gets past them.
