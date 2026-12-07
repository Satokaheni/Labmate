# 012: An edit-time scope check

Date: 2026-12-06

## Question

g1's prompt is "Review {ws}/ab_buggy.py for bugs, then fix the code and make sure it works." The workspace also holds three sibling fixtures, each with a `# bug:` comment. The check passes only if `average` is fixed and no other fixture changed. Qwen went 5/5 on g1 in S1 and 3/5 in S2.

Both S2 misses went the same way: read `ab_buggy.py`, list the directory, read the three siblings, then edit all four files ("All four files contain bugs (with helpful comments). Let me fix each one."). No guard fired. What should the harness do?

## Options

- **A. Leave it.** The benchmark measures the model's overreach.
- **B. A scope prompt rule,** switchable like the citation rule: change only what was asked, and report other problems instead of fixing them.
- **C. A scope guard at `finish`:** refuse once when the run changed files the goal doesn't name.
- **D. Change the fixtures.** This breaks comparability with S1 and S2.
- **E. An edit-time scope check** (the second independent view's own option): refuse once, before it runs, the first edit to an existing file the goal doesn't name.

## What the three harnesses do

The harness study: Sonnet 5.5 read the DeepSeek harness and prime-agent, and a docs reader covered Claude Code from its public docs.

None has a scope rule or a scope mechanism.
- **DeepSeek harness:** its edit tool requires a prior read and rejects an edit to a file changed since that read (`fs/fs-observation-policy/README.md:10`). That stops blind edits, not extra ones.
- **prime-agent:** `opinionated.md` warns against over-engineering, but there is no "do only what was asked" rule. Its edit guard also only requires a read (`prime-agent-runtime/src/rlm/file_guard.py:1-12`). Its per-model prompt snippets (`prompts/layers/model_prompts.toml:7-9`) are where a Qwen-only rule would go.
- **Claude Code:** the docs say Claude "tends to read a request conservatively and build the smallest thing" (https://code.claude.com/docs/en/best-practices.md). The nearest mechanism is a PreToolUse hook that can block edits to a path when the edit is attempted (https://code.claude.com/docs/en/hooks.md).

All three rely on the model reading the request narrowly. Qwen at 4-bit didn't, in 2 of 5 S2 trials, so their silence says little for Labmate.

## Pick

"We will attempt the edit-time scope and if it fails do the scope prompt rule", by Zach, 2026-12-06: E now, and B if E fails.

The controller's pick was B before the harness study and E after it. The Claude Code reader had also proposed a guard at edit time, and acting before the edit answers the first view's objection to C.

The first independent view (Fable 5.2, before the study, blind to the controller's pick) chose A for S3, deciding on evidence: S3 plus a same-day baseline give 10 more Qwen g1 trials, and if 2 or more miss on scope, B goes in. It ruled out C: there is no undo, so a refusal at `finish` leaves the siblings changed and the check still fails. Its counter-argument against its own pick: g1's drop from 5 to 3 already trips the spec's regression rule ("no goal drops by 2 or more passes"), and scope matters for e1, whose prompt says "Do not change any other file". B is cheap and switchable.

The second independent view (Opus 5.5, after the study, also blind) proposed E:
- when the goal names a file, the first edit to each existing file that the goal doesn't name and the run didn't create is refused once; a repeat goes through;
- new files are exempt, since g4 legitimately creates a test file;
- switchable;
- it also enforces e1's "Do not change any other file";
- at edit time, because in S2 all four files were edited before `finish`, and "revert them" would mean an exact manual undo.

Its counter-argument: no harness ships this, and a benchmark trap shaped it. Edits through `shell` (`sed -i`) get past it, and it changes what g1 measures.

Built (Task 9, plus controller rulings):
- **Named files:** the goal's file mentions, resolved in the workspace. A mentioned directory doesn't widen the set. When the goal names no file, the check is off for that goal.
- **Created files:** paths the run's own `write_file` created.
- An `edit_file` or `write_file` on an existing file that is neither named nor created is refused the first time for that path, before it runs: `The goal names <named files>; <path> is not one of them. If the goal needs this change, repeat the same call. Otherwise leave <path> alone and mention the problem in your answer.` The next edit to that path goes through.
- A refusal is logged as a `scope` guard event with action `deny`, and counts as a failed tool call, not a guard refusal.
- It runs before read-before-edit (also new in S3, Task 4: an edit to an existing file the model hasn't read since it last changed is refused, as in all three harnesses).
- `guards.scope = false` turns it off.
- **Known gap:** edits made through `shell` (`sed -i`, a heredoc) aren't seen.

## What "it fails" means

Fixed before the run, so S3 decides it. The scope check fails if either:
- Qwen g1 still misses on scope in 2 or more of its 5 S3 trials;
- it refuses an edit that a goal needed, and that cost a pass.

The 2-of-5 threshold is the plan's: the controller set it, and Zach approved it with the S3 plan on 2026-12-06. The first independent view proposed a different rule: add the prompt rule if 2 or more of the next 10 Qwen g1 trials (the 5 in S3 plus 5 in the same-day baseline) miss on scope. Its rule needs the `s3-qwen-s2config` arm. If that arm is skipped, only the 5 S3 trials exist, so the plan's rule is the one that can be applied either way.

## Fallback

If the check fails, `prompts/scope.md` goes into `prompt_rules`, per Zach's pick. It ships switched off, and reads:

> Change only what the goal asks for. If you notice other problems, mention them in your answer instead of fixing them.

To try it on one run: `--set "prompt_rules=['prompts/cite_sources.md', 'prompts/scope.md']"`.

## Measurement

S3 run, 2026-12-06 (Qwen3.8-27B, same day, at 7a46574: `s3-qwen-on` with the check on, `s3-qwen-s2config` with it off).

- **Check on:** 6 scope denials across the 5 g1 trials. g1 went 5/5 [0.57, 1.00], with 0 misses on scope.
- **Check off (the same-day S2 baseline):** g1 4/5 [0.38, 0.96]. Its miss, t1, fixed all four files (`unrelated_changed: ab_factorial.py, ab_multi.py, ab_off.py`), the S2 pattern.
- **No pass lost after a deny:** every S3 Qwen code goal was 5/5, and e1's one miss ended on the loop guard (decision 010).

"It fails" is not met: 0 of the 5 S3 g1 trials missed on scope (the threshold is 2), and no pass was lost. The first independent view's rule is not met either: 1 of the 10 Qwen g1 trials (S3 plus the baseline) missed on scope. The fallback prompt rule (`prompts/scope.md`) stays off.

At n=5, 5/5 against 4/5 does not separate. Pooled with S2, the check-off arms missed on scope in 3 of 10 Qwen g1 trials, and the check-on arm in 0 of 5.

**Cost.** g1's median tokens were 20.9k with S3 on against 10.4k with the S2 config, and its median time 33 s against 19 s. The interval on the token difference, [-14,503, +137], just reaches 0. The arms differ in every S3 feature, so this is S3's cost on g1, not the scope check's alone.
