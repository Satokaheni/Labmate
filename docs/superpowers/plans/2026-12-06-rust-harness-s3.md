# Labmate Rust harness, stage S3: implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add the stage-3 context features, the fixes decision 008 requires before g2 is measured again, and Zach's S3 calls. The plan stops before the S3 pod run.
- The stage-3 context features:
  - full tool output kept in the event log;
  - a context budget that trims old tool results first and falls back to a model summary;
  - read-before-edit;
  - a tree-sitter symbol index behind `find_symbol` and `read_symbol`.
- Zach's S3 calls:
  - a stricter rule for what verifies a shell run;
  - an edit-time scope check;
  - search moved to the Mac, so the pod runs only the model.

**Architecture:**
- **Context management** is a new `lm-core` module, `context.rs`. It runs between turns of the existing loop:
  - stage 1 replaces old tool-result bodies with stubs, with no model call;
  - stage 2 asks the model for one fixed-template summary, only when stage 1 can't make room;
  - a server overflow error triggers one compaction and one retry.
- **Read-before-edit and the scope check** are guards that judge a call before it runs (`Guards::before_call`). The S2 guards only judged calls after they ran.
- **The symbol index** is a new `lm-tools` module, `symbols/`. It is built lazily per process and refreshed by file mtime.
- **The bench** gains:
  - a search health check before each search trial;
  - interleaved arms (`run.py matrix`);
  - graded g2 verdicts with a main-effects report;
  - blind judging in the repo;
  - a local SearXNG.
- **Every new feature can be switched** in `harness.toml`, and per run with `--set`. The S2 configuration stays runnable as a baseline arm.

**Tech Stack:**
- Rust 1.99 stable, with the existing workspace crates.
- New Rust dependencies: `tree-sitter`, plus the grammar crates `tree-sitter-rust`, `tree-sitter-python`, `tree-sitter-c-sharp` and `tree-sitter-typescript`.
- Bench: Python 3.12 and pytest.
- SearXNG, installed natively on the Mac (Task 15).

**Spec:** `docs/superpowers/specs/2026-12-04-rust-harness-design.md`, sections "Context (stage 3)", "Stages", "The benchmark" and "Run matrix and spend". Decision 008's "Before g2 is measured again" and Zach's 2026-12-06 calls amend it. He asked that each call be grounded in how the DeepSeek harness, prime-agent and Claude Code handle it. Read-only studies of all three, plus two independent views, are in `.superpowers/sdd/2026-12-06-rust-harness-s3/planning/` (git-ignored). Decisions 010-014 (Task 16) carry their findings into the repo.
1. **Plan S3 with g2 fixes:** fold the g2 re-measure into S3's run, after decision 008's list.
2. **Context: "Trim first, summary backstop".** This is DeepSeek's order:
   - stage 1 (no model call): at about 40k tokens, turn the oldest tool results into stubs until the run is back to about 25k, keeping the last 3 whole, and add a harness note with files changed, the last test result and the sources;
   - stage 2: a fixed-template model summary, only if the run is still over the trigger;
   - an overflow error: compact once and retry.
3. **Verification:** "lets try the exit 0 option and if it fails we will do the same, prompt rule". A shell run verifies only if it exits 0 and prints no failure text. If S3 shows that failing, the "checks fail loudly" prompt rule is added. It ships switched off (Task 16).
4. **Scope:** "We will attempt the edit-time scope and if it fails do the scope prompt rule". The first edit to an existing file the goal doesn't name is refused once. A scope prompt rule ships switched off (Task 16).
5. **Where things run:** "Nothing is run on s3 everything should be local with the model being on runpod unless running stuff on the runpod is easier than local". SearXNG moves to the Mac, and the pod serves only the model. Which extra arms run is decided at the go for the pod run, with the cost projection (Task 16).

**What "it fails" means** for calls 3 and 4, fixed now so S3's run decides it:
- **Verification:** the failure-text rule fails if any of these shows up in a trace:
  - a correct check is refused because of a failure marker (a false refusal);
  - a check that failed exits 0, prints failure text that isn't on the list, and counts as verified.
- **Scope:** the scope check fails if either:
  - Qwen g1 still misses on scope in 2 or more of its 5 S3 trials;
  - it refuses an edit that a goal needed and that cost a pass.

**Still parked, not in S3:**
- the parsing minors M3, M5, N1, N2 and parked minor (1) from the S2 leftover fix. All are contrived, and none appears in an S1 or S2 trace;
- the S2 task minors in the S2 ledger;
- M6 (reasoning echo, S6), M7 (chat UX), M8 (Windows quoting), M12 (trace model name), M13 (squash before any push, Zach's call);
- a search query cache (the two independent views disagreed; trials stay independent);
- automatic re-runs of trials whose search failed mid-trial. They are flagged and left out of the counts, and a cell with fewer than 4 valid trials is re-run by hand.

## Global Constraints

- **Location:** all code is under `harness/` in the `labmate-rs` worktree (`/Users/zachstallbohm/Work/Labmate/.claude/worktrees/labmate-rs`). The old Python harness (`services/`, `eval/`, `infrastructure/`) is never modified.
- **Only the model runs on the pod** (Zach, 2026-12-06). These run on the Mac:
  - the harness;
  - the bench;
  - SearXNG;
  - e1's cargo builds;
  - judging.
- **Model-neutral and small-model first.** Nothing may assume a frontier model or a context window above 65,536 tokens. Stage 2's summary is the only model call outside the loop's own turns.
- **Every S3 feature is switchable** in `harness.toml`, and per run with `--set`. `harness/config/harness.toml` ships with everything on.
  - `context.enabled = false` restores S2 behaviour exactly: history is sent unchanged, nothing is estimated, and an overflow is a `model_error`.
  - `guards.read_before_edit = false` and `guards.scope = false` turn those checks off.
  - `guards.failure_markers = []` restores S2's exit-0 rule.
  - Dropping `find_symbol` and `read_symbol` from `tools` removes the symbol tools.
- **Not switchable, because they fix bugs:**
  - no-op edits no longer count as edits (Task 3);
  - `web_search` reports a backend failure as an error and retries once (Task 2).
- **The S2 baseline arm** is `bench/plans/s2-config.sets` (Task 16), one `KEY=VALUE` per line. It must reproduce S2's tools, guards and prompt rules.
- **Guards never call the model** (unchanged from S2).
- **Every model request sets an explicit thinking control and `max_tokens`.** This includes stage 2's summary call, which uses `summary_budget` and `context.summary_max_tokens`.
- **No Claude API:** no Anthropic API key and no per-token billing anywhere. Plumbing smoke runs use `claude -p` on Zach's plan, with the CLAUDE*/ANTHROPIC_* environment scrubbed.
- **Windows:** the tree-sitter grammars compile C through `cc`, which needs nothing beyond MSVC there. This can't be verified here, so it goes on the final review's list.
- **Fixed pod server settings:** llama-server flags are unchanged from S1 (`bench/pod/serve.sh`). Task 15 only removes SearXNG from the pod.
- **Benchmark rules:**
  - unchanged: 5 trials per goal (3 for e1), a fresh process and fresh fixtures every trial;
  - caps of 600 s per goal and 2,700 s for e1.
- **The g2 rubric (`bench/rubrics/g2.md`) does not change.** The graded measure is added next to it, so S1 and S2 verdicts stay comparable.
- **Downloads need Zach's approval:** the SearXNG install (Task 15) stops and asks first. Cargo fetching the new crates during a build is the normal dependency fetch.
- **Spend:** nothing in this plan rents a pod. The S3 run happens only after Zach's go, with its projection, the arms he picks and a hard stop.
- **Read-only material:**
  - Never run anything from `~/Work/prime-agent` or `~/Work/deepseek-harness`, and copy no code from them.
  - Never run any git command in `~/Work/optcg-ai`.
  - The e1 copy and the SearXNG install live under `$LABMATE_BENCH_DIR`. Neither is ever committed or uploaded.
- **Commits:**
  - Stage by exact path.
  - `git -c user.email=7896387+Satokaheni@users.noreply.github.com commit`.
  - The message ends with a blank line and a `Co-Authored-By:` line naming the model that wrote the commit.
  - Never push. Never `git stash`. Never `git add -f`. Never commit `.superpowers/`.
- **Checks before each commit** (from `harness/`):
  - `cargo fmt --all -- --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace`
  - for bench or pod changes: `python -m pytest bench/tests -q`
  - `pre-commit run --files <changed files>`

## Review Focus

1. **Compacted history the server rejects.** After either stage, every assistant tool call must still be followed by its tool result, in order, and the goal message must stay. Tests: Task 5 `trimmed_history_keeps_every_tool_call_answered`; Task 6 `history_after_summary_keeps_goal_and_recent_turns_valid`.
2. **Compaction on every turn.** Each pass rewrites early messages and forces a full re-prefill on llama.cpp. After a pass, the next one must wait until the estimate crosses the trigger again. Test: Task 5 `compaction_waits_until_the_estimate_grows_again`.
3. **Pre-call checks refusing legitimate edits.** These must all be allowed:
   - an edit to a file the model created, or last wrote itself, needs no read;
   - an edit to a new file always passes the scope check;
   - repeating a scope-refused edit goes through.
   Tests: Task 4 `own_write_counts_as_read`; Task 9 `new_files_are_exempt`, `repeating_the_edit_goes_through`.
4. **The symbol index on a real repo.** It skips:
   - `target/` and git-ignored folders;
   - binary and non-UTF-8 files;
   - files over 1 MB.
   A file with syntax errors still yields the symbols tree-sitter can find. Tests: Task 7 `index_ignores_target_and_gitignored_dirs`, `index_survives_broken_and_binary_files`.
5. **Search half down.** Some engines unresponsive, but results returned, is a normal result. A trial skipped by the health check spends no harness time and is left out of pass rates. Tests: Task 2 `partial_engine_failure_with_results_is_ok`; Task 10 `search_down_trial_is_skipped_and_not_counted`.

---

### Task 1: Full tool output reaches the event log

**Files:**
- Modify: `harness/crates/lm-tools/src/lib.rs` (`ToolCtx`), and every tool that caps with `ctx.result_chars` (`fs.rs`, `search.rs`, `web.rs`, `run_tests.rs`, `process.rs`)
- Modify: `harness/crates/lm-core/src/config.rs`, `harness/crates/lm-core/src/agent.rs` (`drive`, `run_call`)
- Test: `harness/crates/lm-core/tests/agent.rs`, `harness/crates/lm-core/tests/config.rs`

**Interfaces:**
- Produces:
  - `ToolCtx.result_chars` is renamed `ToolCtx.max_output_chars`. Tools cap at it as they do today.
  - `HarnessConfig.tool_output_max_chars: usize`, default `1_000_000`. The agent sets `ToolCtx.max_output_chars` from it.
  - History still gets `cap(&out.content, cfg.tool_result_chars)` (16,000 by default).
  - The `tool_result` event keeps `content` (the capped text). When the full text is longer, the event gains `"full_content"` and `"full_chars"`. Neither key appears when nothing was cut.

- [ ] **Step 1:** Write the failing tests:
  - `tool_result_event_keeps_full_text`: a test tool added with `Registry::with_tool` returns 40,000 chars, with `tool_result_chars = 1000`. The history's result is at most 1,100 chars and contains `chars omitted`. The event's `full_content` has all 40,000 chars, and `full_chars == 40000`.
  - `short_result_has_no_full_content`.
  - `tool_output_max_chars_defaults_to_one_million` (in `tests/config.rs`).
- [ ] **Step 2:** Run `cargo test -p lm-core --test agent --test config`. Expected: FAIL.
- [ ] **Step 3:** Implement the rename, the config key and the event fields. `labmate trace` keeps showing `content`.
- [ ] **Step 4:** Run the checks in Global Constraints. Expected: PASS.
- [ ] **Step 5:** Commit: `harness: keep full tool output in the event log; history stays capped`.

### Task 2: `web_search` reports backend failures, retries once, and paces itself

**Files:**
- Modify: `harness/crates/lm-tools/src/web.rs` (`WebSearch`), `harness/crates/lm-tools/src/lib.rs` (`ToolCtx`), `harness/crates/lm-core/src/config.rs`, `harness/crates/lm-core/src/agent.rs` (fill the new `ToolCtx` fields)
- Test: `harness/crates/lm-tools/tests/web.rs` (wiremock, as today)

**Interfaces:**
- Produces:
  - `ToolCtx` gains `search_interval: Duration` and `search_retry_wait: Duration`, from `harness.toml`'s `search_interval_ms` (default 1000) and `search_retry_ms` (default 5000).
  - Every `web_search` result carries `meta = {"backend_failure": bool, "results": <n shown>, "unresponsive": [[engine, reason], ...], "attempts": 1|2}`. `unresponsive` comes from SearXNG's JSON `unresponsive_engines`, or `[]`.
  - These are backend failures:
    - no results while at least one engine is unresponsive;
    - an HTTP 429 or 5xx;
    - a connection error.
    A backend failure is retried once after `search_retry_wait`. If it still fails, the result is `ToolOutput::err` with `backend_failure: true` and the text `search backend failure: <detail>. The search service may be rate-limited; try again later, or use web_fetch on a URL you already know.` The detail is `no results, and these engines did not respond: <engine (reason), ...>`, or the HTTP status, or the connection error.
  - **No results and no unresponsive engine** stays `ok("no results")`, with `backend_failure: false`, and is not retried.
  - **Results with some engines unresponsive** is a normal result. The unresponsive engines still appear in `meta`.
  - **Other HTTP errors** (4xx other than 429) and **invalid JSON** are errors as today, with `backend_failure: true` and no retry.
  - **Pacing:** the `WebSearch` tool instance keeps the time of its last request, and each request waits until `search_interval` has passed since then. Trials run one at a time, so this paces the whole run. This is DeepSeek's client-side rate limit, set slower.

- [ ] **Step 1:** Write the failing tests, with intervals and waits set to a few milliseconds:
  - `empty_results_with_unresponsive_engines_is_a_backend_failure` (asserts 2 attempts reached the server);
  - `retry_that_succeeds_returns_results`;
  - `empty_results_without_unresponsive_engines_is_plain_no_results` (1 attempt);
  - `partial_engine_failure_with_results_is_ok`;
  - `http_429_is_a_backend_failure`;
  - `searches_are_spaced_by_the_interval`.
- [ ] **Step 2:** Run `cargo test -p lm-tools --test web`. Expected: FAIL.
- [ ] **Step 3:** Implement it. The research and citation guards already ignore error results; confirm with the existing guard tests.
- [ ] **Step 4:** Run the checks. Expected: PASS.
- [ ] **Step 5:** Commit: `harness: web_search reports backend failures, retries once and paces requests`.

### Task 3: No-op edits, and what verifies a shell run

**Files:**
- Modify: `harness/crates/lm-tools/src/fs.rs` (`WriteFile`, `EditFile`), `harness/crates/lm-core/src/guards.rs` (`observe`, `observe_verification`, `check_finish`), `harness/crates/lm-core/src/config.rs` (`GuardConfig.failure_markers`)
- Test: `harness/crates/lm-tools/tests/fs.rs`, `harness/crates/lm-core/tests/guards.rs`, `harness/crates/lm-core/tests/config.rs`

**Interfaces:**
- Produces:
  - **No-op edits:**
    - `edit_file` with `old_string == new_string` is an error: `old_string and new_string are identical; nothing to change`.
    - `write_file` with content identical to the existing file is `ok("unchanged: <path> already has this content")`, with `meta = {"changed": false}`.
    - Every successful write or edit that changed the file carries `meta = {"changed": true}`.
    - The guards treat a result with `meta.changed == false` as no edit: no verification reset, no epoch bump, and no entry in the edited list.
  - **The failure-marker rule:**
    - `GuardConfig.failure_markers: Vec<String>` (regexes), validated at load like `research_patterns`. Defaults, from the second independent view:
      - `Traceback \(most recent call last\)`
      - `(?i)\b\d* ?tests? failed\b`
      - `(?m)^FAILED\b`
      - `(?i)\b\d+ failed\b`
      - `test result: FAILED`
      - `panicked at`
    - A bare `AssertionError` is deliberately not a marker, because edge-case checks print it on purpose.
    - A match whose text starts with `0 ` is ignored, so "0 failed" is not a failure.
    - A `shell` run verifies only when it exits 0, passes `command_verifies`, and none of its output matches a marker. Markers are checked on the full output when the tool kept it.
    - Each marker hit logs a guard event `{guard: "verification", action: "marker", message: <the matched line, trimmed to 200 chars>}`, so S3 can count false refusals.
    - When the verification guard refuses `finish` and the most recent run was rejected by a marker, the refusal says: `Your last check of <files> exited 0 but printed: "<line>". A check must exit non-zero when it fails. Fix the code, or make the check fail loudly, then run it again.` Otherwise the S2 text is unchanged.

- [ ] **Step 1:** Write the failing tests:
  - `identical_edit_is_an_error_and_changes_nothing`;
  - `identical_write_reports_unchanged`;
  - `no_op_write_does_not_reset_verification`;
  - `exit_0_with_test_failed_text_does_not_verify`: Gemma's S2 case, where the output contains "Test failed";
  - `exit_0_with_zero_failed_still_verifies`;
  - `assertion_error_text_alone_does_not_block`;
  - `refusal_quotes_the_marker_line`;
  - `marker_hit_is_logged`;
  - `empty_marker_list_restores_the_s2_rule`;
  - `bad_marker_regex_is_a_config_error`.
- [ ] **Step 2:** Run `cargo test -p lm-tools -p lm-core`. Expected: FAIL.
- [ ] **Step 3:** Implement it.
- [ ] **Step 4:** Run the checks. Expected: PASS.
- [ ] **Step 5:** Commit: `harness: no-op edits are not edits; failure text blocks shell verification`.

### Task 4: Read before edit

**Files:**
- Modify: `harness/crates/lm-core/src/guards.rs`, `harness/crates/lm-core/src/config.rs` (`GuardConfig.read_before_edit: bool`, default `true`), `harness/crates/lm-core/src/agent.rs` (`run_call`)
- Test: `harness/crates/lm-core/tests/guards.rs`, `harness/crates/lm-core/tests/agent.rs`

**Interfaces:**
- Consumes: `meta["changed"]` from Task 3.
- Produces:
  - `pub fn before_call(&mut self, name: &str, args: &Value) -> Option<(&'static str, String)>` on `Guards`. It returns `(guard name, refusal text)` when the call must not run. Task 9 adds the scope check to the same function.
  - `pub fn forget_read(&mut self, path: &str)`, which Task 5 calls when compaction masks a read.
  - **State:** each file's content hash, keyed by resolved path, as of the model's last read or its own last write of it.
  - **What records the current hash:**
    - a successful `read_file` (any offset and limit);
    - a successful `read_symbol`, via its `meta["path"]` (Task 8);
    - a successful `write_file` or `edit_file`.
  - **What is refused:** `edit_file` or `write_file` on an existing file with no recorded hash, or with a hash that no longer matches (the file was changed by `shell` or another tool). Writing a new file needs no read. The refusal texts are:
    - `Read <path> before editing it.`
    - `<path> changed since you last read it; read it again before editing.`
  - **In `run_call`:** a refused call does not run. Its result is `ToolOutput::err(<text>)`, counted as a failed tool call (not a guard refusal), and a guard event `{guard: <name>, action: "deny", message}` is logged.
  - **A read later masked by compaction no longer counts** (`forget_read`). This follows the second independent view: the model can't see that text any more, and Claude Code re-reads files after it compacts.

- [ ] **Step 1:** Write the failing tests. Each also checks the file on disk.
  - `edit_without_read_is_denied_and_not_run`;
  - `read_then_edit_is_allowed`;
  - `own_write_counts_as_read` (write a new file, then edit it);
  - `external_change_requires_a_new_read` (read, change the file directly on disk, then edit);
  - `writing_a_new_file_needs_no_read`;
  - `forgotten_read_requires_a_new_read`;
  - `read_before_edit_off_allows_an_unread_edit`;
  - `denied_edit_is_a_failed_call_not_a_refusal`: an agent test asserting `failed_tool_calls == 1`, `guard_refusals == 0`, and a `deny` event.
- [ ] **Step 2:** Run `cargo test -p lm-core`. Expected: FAIL.
- [ ] **Step 3:** Implement it. Resolve paths with the workspace resolver the guards already use.
- [ ] **Step 4:** Run the checks. Expected: PASS.
- [ ] **Step 5:** Commit: `harness: refuse an edit to a file not read since it last changed`.

### Task 5: Context budget, stage 1 (trim old tool results)

**Files:**
- Create: `harness/crates/lm-core/src/context.rs`
- Modify:
  - `harness/crates/lm-core/src/agent.rs` (`drive`; `Agent::with_context_limits`);
  - `harness/crates/lm-core/src/config.rs` (`ContextConfig`);
  - `harness/crates/lm-store/src/lib.rs` (`EventKind::Compaction`, `"compaction"`);
  - `harness/crates/lm-cli/src/run.rs` (pass the model's limits; `--json` gains `compactions` and `summaries`);
  - `harness/crates/lm-cli/src/trace.rs` (show compaction events).
- Test: `harness/crates/lm-core/tests/context.rs` (new), `harness/crates/lm-core/tests/agent.rs`, `harness/crates/lm-cli/tests/cli.rs`

**Interfaces:**
- Consumes: `Guards::forget_read` (Task 4).
- Produces:
  - `pub struct ContextConfig` in `harness.toml`'s `[context]`. Fields and defaults:
    - `enabled: bool = true`;
    - `compact_at: f64 = 0.70`;
    - `compact_to: f64 = 0.45`;
    - `keep_recent: usize = 3`;
    - `summary_max_tokens: u32 = 2048` (used by Task 6);
    - `summary_prompt: PathBuf = "prompts/summary.md"` (used by Task 6).
    - Validation: `0 < compact_to < compact_at < 1`.
  - `Agent::with_context_limits(self, context_window: u32, max_tokens: u32, summary_budget: u32) -> Agent`. The CLI passes the model's values. Without it, context management is off.
  - `limit = context_window - max_tokens`, the prompt room that leaves space for the reply. The trigger is `compact_at * limit`, about 40k for Qwen's 65,536 and 8,192, and the target is `compact_to * limit`, about 25.8k.
  - `pub struct Estimator`:
    - `fn calibrate(&mut self, request_chars: usize, prompt_tokens: u64)`;
    - `fn estimate(&self, request_chars: usize) -> u64`.
    - `request_chars` counts every message and the tool specs as JSON.
    - The estimate is the last reported `prompt_tokens` plus `(request_chars - chars at that request) * ratio`, where `ratio` is the last request's tokens per char. When chars went down (after a trim), it is `request_chars * ratio`.
    - Before the first response, `ratio = 0.34` tokens per char, which is conservative for JSON and code.
  - `pub struct Facts`, updated by the agent after every tool result, whatever the guard settings:
    - files changed (from `meta.changed`);
    - the last `run_tests` result (passed or failed, with its summary line);
    - sources: URL and title from `web_search` result lines, and URLs from successful `web_fetch` calls, in first-seen order and deduplicated.
    - `fn note(&self, masked: usize) -> String` renders the harness note: `[context note] To stay under the context window, the harness replaced <masked> earlier tool results with stubs (the calls are still listed). Files changed: …. Last test run: …. Sources seen: <url — title>, ….` Empty parts read `none`.
  - `pub fn trim(history: &mut Vec<Message>, goal_start: usize, keep_recent: usize, target: u64, estimate: &dyn Fn(&[Message]) -> u64) -> TrimReport`:
    - Walks tool results from `goal_start`, oldest first, stopping before the last `keep_recent` tool results.
    - Replaces each result's content with `[dropped to save context: <tool>(<arguments, first 80 chars>) returned <N> chars; call it again if you need it]`, until the estimate is at or under `target`.
    - Also replaces string values over 500 chars in older assistant tool-call arguments (for example a whole file in `write_file`'s `content`) with `[dropped to save context: <N> chars]`, keeping the arguments valid JSON.
    - Skips results already masked. Never removes or reorders a message.
    - Returns `TrimReport { masked_results, masked_args, unread_paths: Vec<String>, estimate_after }`. `unread_paths` lists the paths of masked `read_file` and `read_symbol` results.
  - **In `drive`, before each model call**, when `context.enabled` and the limits are known, and the estimate is above the trigger:
    1. run `trim` to the target;
    2. call `forget_read` for each unread path;
    3. replace any earlier note's text with `[superseded by a later context note]`;
    4. append the new note as a user message;
    5. log `EventKind::Compaction` with `{stage: "trim", estimate_before, estimate_after, limit, masked_results, masked_args}`;
    6. bump `RunStats.compactions`.
  - **When a pass may run again:** only when the estimate is above the trigger and has grown by at least `trigger - target` since the last pass ended. With the defaults, that means crossing the trigger again; with the tiny smoke-test thresholds, it stops a pass on every turn.
  - **If stage 1 leaves the estimate above the trigger,** stage 2 (Task 6) runs. Until Task 6 lands, a run still above `limit` ends `Blocked("context window full: about <n> tokens of <limit> after compaction")`, and a run between the trigger and `limit` continues.
  - `RunStats` gains `compactions: u32` and `summaries: u32`. Both are in the `end` event and in `labmate run --json`.

- [ ] **Step 1:** Write the failing tests (`FakeModel`; usage numbers scripted so the estimate is known):
  - `trim_masks_oldest_results_and_keeps_recent`;
  - `trimmed_history_keeps_every_tool_call_answered`;
  - `trim_shrinks_large_old_tool_call_arguments_to_valid_json`;
  - `compaction_waits_until_the_estimate_grows_again`;
  - `note_lists_changed_files_last_test_and_sources`;
  - `earlier_note_is_superseded`;
  - `masked_read_is_forgotten_by_read_before_edit`;
  - `context_disabled_sends_history_unchanged`;
  - `estimate_calibrates_from_reported_usage`;
  - `run_json_reports_compactions` (lm-cli).
- [ ] **Step 2:** Run `cargo test -p lm-core -p lm-cli`. Expected: FAIL.
- [ ] **Step 3:** Implement `context.rs` and wire it into `drive`.
- [ ] **Step 4:** Run the checks. Expected: PASS.
- [ ] **Step 5:** Commit: `harness: trim old tool results to stay under the context window`.

### Task 6: Context budget, stage 2 (summary backstop) and overflow retry

**Files:**
- Modify:
  - `harness/crates/lm-model/src/types.rs` (`ChatRequest`);
  - `harness/crates/lm-model/src/openai.rs`, `harness/crates/lm-model/src/claude_cli.rs` (request overrides);
  - `harness/crates/lm-model/src/config.rs` (`summary_budget`);
  - `harness/crates/lm-model/src/error.rs` (`is_context_overflow`);
  - `harness/crates/lm-core/src/context.rs`, `harness/crates/lm-core/src/agent.rs`.
- Create: `harness/config/prompts/summary.md`
- Test: `harness/crates/lm-model/tests/openai.rs`, `harness/crates/lm-model/tests/config.rs`, `harness/crates/lm-core/tests/context.rs`, `harness/crates/lm-core/tests/agent.rs`

**Interfaces:**
- Consumes: Task 5's `trim`, `Estimator`, `Facts` and `ContextConfig`.
- Produces:
  - `ChatRequest` gains `pub max_tokens: Option<u32>` and `pub thinking_budget: Option<u32>`. `None` keeps the model's configured values, so every existing call site passes `None`.
    - The OpenAI client applies both.
    - `claude_cli` ignores both and says so in its doc comment (it has `effort` only).
  - `ModelConfig.summary_budget: u32`, from `models.toml`'s `summary_budget` (default 0). The summary call uses `max(summary_budget, min_budget)`.
  - `ModelError::is_context_overflow(&self) -> bool`. It is true when the error text contains, case-insensitively:
    - `exceeds the available context size` (llama.cpp's wording);
    - `context length`;
    - `context size`;
    - `maximum context`.
  - `summary.md`: a fixed template. The sections are Goal, Files changed, Tests, Sources (`URL — what it supports`), Done so far, and Next step. The rules: do not call tools; keep exact paths, URLs, commands and error messages; write at most 600 words.
  - **Stage 2** runs when stage 1 leaves the estimate above the trigger.
    - The request is the current history plus one user message holding `summary.md`, with the same tool specs, so llama.cpp reuses the cached prefix. It sets `max_tokens = context.summary_max_tokens` and the summary budget.
    - The reply text replaces history from just after the goal message up to the start of the last `keep_recent` assistant turns. Each kept turn is an assistant message plus its tool results.
    - The text goes in as one user message: `[summary of earlier work, written by the model]` plus the reply.
    - A `Compaction` event logs `{stage: "summary", ...}`, and `RunStats.summaries` is bumped.
    - An empty reply ends the run `Blocked("context window full: the summary call returned no text")`.
    - After stage 2, an estimate still above `limit` ends `Blocked("context window full: about <n> tokens of <limit> after compaction")`.
  - **Overflow retry:**
    - When a model call fails with `is_context_overflow()` and `context.enabled`, the agent runs stage 1 to the target, ignoring the trigger, then stage 2 if needed, then retries the same turn once. This logs a `Compaction` event with `stage: "overflow"`.
    - A second overflow in that turn ends `Blocked("context window full: the server rejected the request after compaction")`.
    - With `context.enabled = false`, an overflow stays a `model_error`, as in S2.

- [ ] **Step 1:** Write the failing tests:
  - `request_overrides_replace_model_defaults` (openai: the request body has `max_tokens: 2048` and the thinking field);
  - `summary_budget_defaults_to_zero`;
  - `llama_cpp_overflow_text_is_recognized`, using `the request exceeds the available context size, try increasing it`;
  - `summary_runs_only_when_trimming_is_not_enough`;
  - `summary_request_reuses_the_history_prefix` (the summary request's messages start with the previous request's messages);
  - `history_after_summary_keeps_goal_and_recent_turns_valid`;
  - `empty_summary_ends_blocked`;
  - `overflow_error_compacts_and_retries_once`;
  - `second_overflow_ends_blocked`;
  - `overflow_with_context_disabled_is_a_model_error`.
- [ ] **Step 2:** Run `cargo test -p lm-model -p lm-core`. Expected: FAIL.
- [ ] **Step 3:** Implement it.
- [ ] **Step 4:** Run the checks. Expected: PASS.
- [ ] **Step 5:** Commit: `harness: model-written summary as the compaction backstop; retry once after an overflow`.

### Task 7: The symbol index

**Files:**
- Create: `harness/crates/lm-tools/src/symbols/mod.rs`, `harness/crates/lm-tools/src/symbols/lang.rs`
- Modify: `harness/crates/lm-tools/Cargo.toml`, `harness/Cargo.toml` (workspace dependencies), `harness/crates/lm-tools/src/lib.rs` (`pub mod symbols`)
- Create: `harness/crates/lm-tools/tests/symbols.rs`, plus fixtures under `harness/crates/lm-tools/tests/fixtures/symbols/`: one small file per language, a git-ignored folder, a `target/` folder, a file with syntax errors and a binary file

**Interfaces:**
- Produces:
  - `pub struct Symbol { pub name: String, pub kind: SymbolKind, pub path: String, pub start_line: usize, pub end_line: usize, pub signature: String }`:
    - `name` is qualified:
      - Rust `impl Game { fn seat_copy }`, and `impl Trait for Game`, give `Game::seat_copy`;
      - `mod m { fn f }` gives `m::f`;
      - Python, C# and TypeScript class members give `Class.method`.
    - `path` is workspace-relative, with `/` separators.
    - Lines are 1-based.
    - `signature` is the declaration's first line, trimmed, at most 200 chars.
  - `pub enum SymbolKind { Function, Method, Struct, Enum, Trait, Class, Interface, Const, Type, Module }`, whose `as_str()` gives lower-case names.
  - `pub struct SymbolIndex`, with:
    - `pub fn build(root: &Path) -> SymbolIndex`;
    - `pub fn refresh(&mut self, root: &Path)`, which re-parses files whose mtime changed and drops deleted ones;
    - `pub fn find(&self, query: &str, kind: Option<SymbolKind>) -> Vec<&Symbol>`. Match order:
      1. an exact qualified name;
      2. else, the last segment equals `query`;
      3. else, a case-insensitive substring.
      Results are sorted by path, then line.
  - Languages by extension: `.rs` Rust, `.py` Python, `.cs` C#, `.ts` TypeScript, `.tsx` TSX.
  - The walk uses `ignore::WalkBuilder`, like `search.rs`. It also skips `target/` and `node_modules/`, files over 1 MB, and non-UTF-8 files.
- Dependency versions: pin the newest `tree-sitter` that all four grammar crates support. Confirm with `cargo tree -d` that only one `tree-sitter` is in the build, and record the versions in the commit message.

- [ ] **Step 1:** Write the failing tests:
  - `rust_impl_methods_are_qualified_by_type`: the fixture's `impl Game { pub fn seat_copy(&self, seat: u8) -> u8 {...} }` yields one `Game::seat_copy` (`Method`), with the right lines and a signature starting `pub fn seat_copy`;
  - `rust_trait_impl_and_module_items`;
  - `python_methods_are_qualified_by_class`;
  - `csharp_and_typescript_members_are_found`;
  - `find_prefers_exact_then_last_segment_then_substring`;
  - `index_ignores_target_and_gitignored_dirs`;
  - `index_survives_broken_and_binary_files`;
  - `refresh_picks_up_an_edited_file` (a temp-dir copy, rewritten, with a later mtime).
- [ ] **Step 2:** Run `cargo test -p lm-tools --test symbols`. Expected: FAIL.
- [ ] **Step 3:** Implement it by walking each syntax tree, with a per-language table of node kinds in `lang.rs`.
- [ ] **Step 4:** Run the checks. Then run the ignored timing test `cargo test -p lm-tools --test symbols -- --ignored index_builds_on_the_e1_engine_quickly`, which never runs in CI. It indexes `$LABMATE_BENCH_DIR/e1-base/engine` when that exists. Expected: under 5 s, and it finds `Game::seat_copy`.
- [ ] **Step 5:** Commit: `harness: tree-sitter symbol index for Rust, Python, C# and TypeScript`.

### Task 8: `find_symbol` and `read_symbol`

**Files:**
- Create: `harness/crates/lm-tools/src/symbols/tools.rs`
- Modify: `harness/crates/lm-tools/src/lib.rs` (register both tools; add them to `BUILTIN_NAMES`), `harness/config/harness.toml` (add both after `"grep"`)
- Test: `harness/crates/lm-tools/tests/symbols.rs`, `harness/crates/lm-core/tests/guards.rs`

**Interfaces:**
- Consumes: `SymbolIndex` (Task 7); read recording in `Guards` (Task 4).
- Produces:
  - **`find_symbol {name: string, kind?: string}`:**
    - one line per match, `path:start-end  kind  name  signature`, at most 30;
    - past 30, one more line: `… and N more; pass a qualified name or a kind`;
    - no match gives `ok("no symbol matches <name>")`;
    - an unknown `kind` is an error listing the valid kinds.
  - **`read_symbol {name: string, path?: string}`:**
    - the symbol's source lines, numbered like `read_file` and capped at `max_output_chars`;
    - `meta = {"path": <workspace-relative>, "start": n, "end": m}`;
    - several matches without a `path` is an error listing them (`path:start  name`) and asking for `path`.
  - Both tools share one `SymbolIndex` per process. It is built on first use and refreshed before every call.
  - Descriptions:
    - `find_symbol`: "Find where a function, method, type or class is defined, by name, across Rust, Python, C# and TypeScript files."
    - `read_symbol`: "Read the full source of one symbol by name."
  - A successful `read_symbol` records a read of its file for read-before-edit.

- [ ] **Step 1:** Write the failing tests:
  - `find_symbol_lists_matches_with_locations`;
  - `find_symbol_caps_at_30_and_says_how_many_more`;
  - `read_symbol_returns_the_numbered_body_and_meta`;
  - `ambiguous_read_symbol_lists_the_matches`;
  - `read_symbol_counts_as_a_read_for_edits` (in `tests/guards.rs`).
- [ ] **Step 2:** Run `cargo test -p lm-tools -p lm-core`. Expected: FAIL.
- [ ] **Step 3:** Implement the tools and register them.
- [ ] **Step 4:** Run the checks. Expected: PASS.
- [ ] **Step 5:** Commit: `harness: find_symbol and read_symbol tools`.

### Task 9: Edit-time scope check

**Files:**
- Modify: `harness/crates/lm-core/src/guards.rs` (`before_call`), `harness/crates/lm-core/src/config.rs` (`GuardConfig.scope: bool`, default `true`)
- Test: `harness/crates/lm-core/tests/guards.rs`, `harness/crates/lm-core/tests/agent.rs`

**Interfaces:**
- Consumes: `before_call` and the `deny` handling from Task 4; `file_mentions` (S2).
- Produces:
  - **Named files:** the goal's file mentions, resolved in the workspace, whether they exist or not. With no named file, the check is off for that goal.
  - **Created files:** paths the run's own `write_file` created.
  - **The check:** in `before_call`, an `edit_file` or `write_file` on an existing file that is neither named nor created is refused the first time for that path. The text is: `The goal names <named files>; <path> is not one of them. If the goal needs this change, repeat the same call. Otherwise leave <path> alone and mention the problem in your answer.`
    - The next edit to that path goes through.
    - The event is `{guard: "scope", action: "deny"}`.
    - The scope check runs before read-before-edit.
  - **Edits made through `shell`** (for example `sed -i`) are not seen. This is a known gap, recorded in decision 012.

- [ ] **Step 1:** Write the failing tests:
  - `g1_sibling_edit_is_refused_once`: the S2 trace shape, with the goal naming `ab_buggy.py` and an edit to `ab_factorial.py`;
  - `repeating_the_edit_goes_through`;
  - `new_files_are_exempt`;
  - `files_the_run_created_are_exempt`;
  - `goal_naming_no_file_turns_the_check_off`;
  - `scope_off_allows_everything`;
  - `e1_prompt_names_copy_rs`: the e1 prompt from `goals.toml` names `engine/crates/core/src/copy.rs`, and an edit to another engine file is refused once.
- [ ] **Step 2:** Run `cargo test -p lm-core`. Expected: FAIL.
- [ ] **Step 3:** Implement it.
- [ ] **Step 4:** Run the checks. Expected: PASS.
- [ ] **Step 5:** Commit: `harness: refuse once an edit to a file the goal does not name`.

### Task 10: Search health check and per-trial counts

**Files:**
- Create: `harness/bench/labbench/search.py`
- Modify: `harness/bench/labbench/runner.py`, `harness/bench/labbench/stats.py`
- Test: `harness/bench/tests/test_search.py`, `harness/bench/tests/test_runner.py`, `harness/bench/tests/test_stats.py`

**Interfaces:**
- Produces:
  - `canary(url: str, query: str = "wikipedia", attempts: int = 3, wait_s: float = 30.0, timeout_s: float = 15.0) -> dict`:
    - returns `{"ok": bool, "attempts": int, "results": int, "error": str | None}`;
    - sends `GET <url>/search?q=<query>&format=json`;
    - is ok on the first attempt with one or more results.
  - `searxng_url(config_dir: Path, sets: list[str]) -> str`: the harness config's `searxng_url`, with any `searxng_url=` override from `sets` applied.
  - **Before each trial** of a goal whose `needs` includes `"searxng"`, the runner runs `canary`. On failure, the harness does not run, and the row records:
    - `status: "search_down"`;
    - `check: {"pass": false, "skipped": "search down"}`;
    - `judge: None`;
    - the `canary` result.
    Every row of such a goal records `canary`.
  - **After a trial that ran,** the runner reads its `events.db` (read-only) and adds to the row:
    - `searches`, the count of `web_search` results;
    - `search_failures`, the count with `meta.backend_failure` true.
  - **`stats`:**
    - `search_down` rows are left out of every `n` and every pass rate;
    - new columns: `skipped` (search_down rows), `search fail` (the sum of `search_failures`), and `compactions` (the sum of the harness's `compactions` + `summaries`, 0 when absent).

- [ ] **Step 1:** Write the failing tests. Use a local HTTP server fixture for SearXNG, and monkeypatch `time.sleep`.
  - `canary_ok_with_results`;
  - `canary_retries_then_fails`;
  - `search_down_trial_is_skipped_and_not_counted` (the stub harness is never started);
  - `search_failures_are_counted_from_events`;
  - `goals_without_searxng_skip_the_canary`;
  - `summary_shows_skipped_search_fail_and_compactions`.
- [ ] **Step 2:** Run `python -m pytest bench/tests -q`. Expected: FAIL.
- [ ] **Step 3:** Implement it.
- [ ] **Step 4:** Run the checks. Expected: PASS.
- [ ] **Step 5:** Commit: `bench: search health check before each search trial; count search failures and compactions`.

### Task 11: Interleaved arms (`run.py matrix`)

**Files:**
- Create: `harness/bench/labbench/matrix.py`
- Modify: `harness/bench/labbench/runner.py` (split `run_trials` into `open_run`, `run_one` and `close_run`; `run_trials` becomes a loop over them, with unchanged behaviour), `harness/bench/run.py` (the `matrix` subcommand)
- Test: `harness/bench/tests/test_matrix.py`; every existing `test_runner.py` test passes unchanged

**Interfaces:**
- Produces:
  - **The plan file** is TOML:
    - top level: `model = "<models.toml name>"`, `seed = <int>`, and optionally `trials = <int>`;
    - each `[[arm]]`: `name`, `goals = [...]`, `sets = [...]`, and optionally `sets_file = "<path, one KEY=VALUE per line>"`.
  - **`run.py matrix <plan.toml> --runs-dir <dir> --date <YYYY-MM-DD> [--skip-arm NAME]... [--server-info F] [--price-per-hour P] [--harness-config D]`:**
    - creates `<runs-dir>/<arm name>-<date>` for each arm that isn't skipped;
    - each is an ordinary run directory, so `summarize`, `judge`, `blind` and `effects` work on it unchanged.
  - **Order:**
    - goals run in the order they first appear across arms;
    - for each goal and each trial `t`, every arm with that goal runs trial `t`, in an order shuffled by `random.Random(seed * 1000 + t)`;
    - so shared goals interleave and the rest run back to back.
  - **Abort rules:**
    - an exit-2 trial in any arm aborts the whole matrix;
    - 3 consecutive `model_error` trials across arms abort it too, context overflows excluded;
    - each arm's `meta.json` records the reason.
  - **One model per plan file:** a model swap happens between two `matrix` invocations.

- [ ] **Step 1:** Write the failing tests. The stub harness appends each run to an order log.
  - `matrix_interleaves_a_shared_goal_across_arms`;
  - `matrix_order_is_reproducible_from_the_seed`;
  - `skip_arm_leaves_no_directory`;
  - `matrix_arm_dirs_summarize_like_plain_runs`;
  - `exit_2_in_one_arm_aborts_every_arm`;
  - `sets_file_lines_become_sets`.
- [ ] **Step 2:** Run `python -m pytest bench/tests -q`. Expected: FAIL (new tests only).
- [ ] **Step 3:** First split `run_trials` and confirm the old tests still pass. Then add `matrix.py` and the subcommand.
- [ ] **Step 4:** Run the checks. Expected: PASS.
- [ ] **Step 5:** Commit: `bench: run several arms interleaved trial by trial`.

### Task 12: Graded g2 verdicts and main effects

**Files:**
- Modify: `harness/bench/labbench/judge.py`, `harness/bench/labbench/stats.py`, `harness/bench/run.py` (`judge` options; the `effects` subcommand)
- Test: `harness/bench/tests/test_judge.py` (new), `harness/bench/tests/test_stats.py`

**Interfaces:**
- Produces:
  - **`judge.record(out, goal, trial, verdict, reason, items: list[bool] | None = None, claims: tuple[int, int] | None = None)`:**
    - `items` holds rubric items 1-4 and must have 4 entries.
    - `pass` with a false item is an error, and so is `fail` with every item true.
    - `claims` is `(supported, total)`, with `1 <= total` and `0 <= supported <= total`.
    - Both are stored in the judge file, and in the row as `judge_detail: {"items": [...], "claims_supported": s, "claims_total": t}`.
  - **CLI:** `run.py judge <run> g2 <t> pass|fail "<reason>" [--items 1,1,0,1] [--claims 9/12]`.
  - **`stats`:** the g2 line gains `supported`, the mean of `claims_supported / claims_total` over trials judged with claims, or `-` when there are none.
  - **`run.py effects <rule-on-guard-on> <rule-on-guard-off> <rule-off-guard-on> <rule-off-guard-off> [--goal g2]`** prints, for pass rate and for supported share:
    - the rule main effect: the mean of the two rule-on cells minus the mean of the two rule-off cells;
    - the guard main effect, computed the same way;
    - the interaction;
    - a bootstrap 95% interval for each: 2,000 resamples of trials within each cell, with `random.Random(0)`.
    - It leaves out `search_down` rows, and prints each cell's `n` and its count of trials with `search_failures > 0`.

- [ ] **Step 1:** Write the failing tests:
  - `record_stores_items_and_claims`;
  - `pass_with_a_failed_item_is_rejected`;
  - `claims_outside_range_are_rejected`;
  - `summary_shows_supported_share_for_g2`;
  - `effects_computes_main_effects_with_intervals`: rule-on cells support 0.8 and rule-off cells 0.4 in every trial, with no guard effect. The rule effect is +0.40, the guard effect 0.00, and both intervals have zero width.
  - `effects_leaves_out_search_down_trials`.
- [ ] **Step 2:** Run `python -m pytest bench/tests -q`. Expected: FAIL.
- [ ] **Step 3:** Implement it, in the style of `stats.py`'s bootstrap helper.
- [ ] **Step 4:** Run the checks. Expected: PASS.
- [ ] **Step 5:** Commit: `bench: graded g2 verdicts and a main-effects report for the 2x2`.

### Task 13: Blind judging in the repo

**Files:**
- Create: `harness/bench/labbench/blind.py`, `harness/bench/rubrics/g2-standard.md`, `harness/bench/rubrics/g2-judge-brief.md`
- Modify: `harness/bench/run.py` (`blind` and `unblind` subcommands)
- Test: `harness/bench/tests/test_blind.py`

**Interfaces:**
- Consumes: `judge.record` with `items` and `claims` (Task 12).
- Produces:
  - **`run.py blind <out dir> <run> [<run> ...] [--goal g2]`** writes, per trial:
    - `<out>/<id>/answer.txt`;
    - `<out>/<id>/evidence.json`: the run's non-finish tool calls and their results. Each result comes from the event's `full_content` when present, else `content`, capped at 8,000 chars. Workspace paths become `<ws>`. There is no system prompt, no guard event, no compaction note and no earlier finish draft.
    - Each `<id>` is a random 4-letter id. The map from id to run and trial goes to `<out>-map.json`, outside `<out>`.
    - `search_down` trials are left out.
  - **`run.py unblind <verdicts.json> <map.json> --judge <name>`** records every verdict through `judge.record`, with the reason prefixed `[blind <id>, <judge>]`.
    - The verdicts file: `{"<id>": {"verdict": "pass"|"fail", "reason": "...", "items": [b, b, b, b], "claims_supported": s, "claims_total": t}}`.
  - **The two documents:**
    - `g2-standard.md` is S1's reading of the rubric.
    - `g2-judge-brief.md` is the S2 judge brief, extended with how to count claims: a claim is one descriptive sentence that item 2 applies to, and it is supported when a citation next to it points to a source that says it.
    - Both are copied from the S2 judging folder, whose path is given in the dispatch.

- [ ] **Step 1:** Write the failing tests:
  - `blind_set_hides_the_arm`: no run path, model name, system prompt or context note appears under `<out>`, and every id is 4 lower-case letters;
  - `blind_evidence_prefers_full_content`;
  - `unblind_records_every_verdict_with_the_blind_id`;
  - `unblind_rejects_an_id_missing_from_the_map`.
- [ ] **Step 2:** Run `python -m pytest bench/tests -q`. Expected: FAIL.
- [ ] **Step 3:** Implement `blind.py` on the S2 script's logic, and add the two documents.
- [ ] **Step 4:** Run the checks. Expected: PASS.
- [ ] **Step 5:** Commit: `bench: blind g2 judging with graded verdicts`.

### Task 14: e1 readiness

**Files:**
- Modify:
  - `harness/bench/labbench/goals.toml` (a per-goal `sets` list);
  - `harness/bench/labbench/runner.py` (per-goal sets; the e1 environment);
  - `harness/bench/labbench/e1.py` (`cargo_env`, `check`);
  - `harness/bench/e1/make_e1.py` (`verify`).
- Test: `harness/bench/tests/test_e1.py`, `harness/bench/tests/test_runner.py`

**Interfaces:**
- Produces:
  - **Per-goal sets:** each goal in `goals.toml` may carry `sets = [...]`. The runner passes them as `--set` before the arm's own sets, so an arm's setting wins.
  - **e1's limits:** e1 gets `sets = ["max_iterations=150", "shell_timeout_s=600"]`, my call, so the 2,680 s deadline ends an e1 run rather than the 40-call budget or a 120 s cold `cargo test`. The first independent view named these limits as e1's top risk.
  - **The cargo environment:** `cargo_env()` also drops `CARGO_BUILD_TARGET_DIR`. The runner passes `env=e1.cargo_env()` to the harness process of every e1 trial, so the model's cargo builds use the copy's own `engine/target` (R16).
  - **`e1.check`** reports new files at the workspace root, outside `engine/` and other than `E1_TASK.md`, as `new_files`. As in g1, they are reported, not failed.
  - **`make_e1.py verify`:**
    - first runs the full `cargo test -p optcg_core` on the intact copy, with a 1,500 s timeout;
    - reads the copy-test count from cargo's `test result: ok. N passed` line, where it used to match `5 passed` literally.
  - These close M9, and the Task 3 minors from the S0-S1 ledger: root-level new files, `CARGO_BUILD_TARGET_DIR`, verify's missing timeout and the brittle match.

- [ ] **Step 1:** Write the failing tests:
  - `goal_sets_come_before_arm_sets`;
  - `e1_trial_runs_with_cargo_env` (the stub harness prints its environment);
  - `cargo_env_drops_both_target_dir_variables`;
  - `e1_check_reports_new_root_files`;
  - `verify_reads_the_test_count`.
- [ ] **Step 2:** Run `python -m pytest bench/tests -q`. Expected: FAIL.
- [ ] **Step 3:** Implement it, then run `python bench/e1/make_e1.py verify`. Expected: the intact copy passes in full, and all 5 copy tests fail after the removal.
- [ ] **Step 4:** Run the checks. Expected: PASS.
- [ ] **Step 5:** Commit: `bench: e1 per-goal limits, cargo environment and verify checks`.

### Task 15: SearXNG on the Mac; the pod serves only the model

**Files:**
- Create: `harness/bench/search/searxng.sh`, `harness/bench/search/searxng.lock`
- Modify:
  - `harness/bench/pod/setup.sh` (remove the SearXNG block);
  - `harness/bench/pod/tunnel.sh` (remove the 18080 forward);
  - `harness/config/harness.toml` (`searxng_url = "http://127.0.0.1:8888"`);
  - `harness/bench/labbench/runner.py` (record the SearXNG commit and a start-of-run canary in `meta.json`).
- Test: `harness/bench/tests/test_search_script.py` (new, with fake `git` and `pip` on `PATH`, as `test_pod_scripts.py` does), `harness/bench/tests/test_pod_scripts.py` (updated)

**Interfaces:**
- Produces:
  - **`searxng.sh install|start|stop|status`**, working under `$LABMATE_BENCH_DIR/searxng`:
    - `install`:
      - clones `https://github.com/searxng/searxng` at the commit in `searxng.lock`;
      - makes a venv with the bench's Python and installs it, the same steps `setup.sh` used on the pod;
      - writes `settings.yml`: bind `127.0.0.1`, port `8888`, `formats: [html, json]`, `limiter: false`, `image_proxy: false`, a random `secret_key`, default engines.
    - `start` runs it with nohup, a pid file and a log in that folder.
    - `stop` kills it by pid.
    - `status` runs the bench canary and prints `ok` or the error.
  - **`searxng.lock`** holds one commit hash, chosen at install time.
  - **The pod:** `setup.sh` no longer installs or starts SearXNG, and `tunnel.sh` forwards only 18000.
  - **`meta.json`** gains `searxng: {"commit": ..., "canary": {...}}` for runs that include a search goal.

- [ ] **Step 1:** Write the failing tests:
  - `settings_bind_localhost_only_with_json_and_no_limiter`;
  - `install_uses_the_locked_commit`;
  - `status_runs_the_canary`;
  - `setup_no_longer_starts_searxng`;
  - `tunnel_forwards_only_the_model_port`;
  - `meta_records_searxng_commit_and_canary`.
- [ ] **Step 2:** Run `python -m pytest bench/tests -q`. Expected: FAIL.
- [ ] **Step 3:** Implement the script and the pod changes.
- [ ] **Step 4:** **Stop and ask Zach** before the real install. It downloads the SearXNG source from github.com/searxng/searxng and its Python dependencies from PyPI. Give the measured download size, from a `pip download --no-deps` dry list and the repo size. Only after his yes, run `bash bench/search/searxng.sh install`, then `start`, then `status`. Expected: `ok`.
- [ ] **Step 5:** Run the checks. Expected: PASS.
- [ ] **Step 6:** Commit: `bench: SearXNG runs on the Mac; the pod serves only the model`.

### Task 16: Configs, docs, smoke runs, and stop before the pod

**Files:**
- Modify:
  - `harness/config/harness.toml` (`[context]`, `guards.read_before_edit`, `guards.scope`, `guards.failure_markers`, `search_interval_ms`, `search_retry_ms`, the symbol tools);
  - `harness/config/models.toml` (`summary_budget = 0` on each model);
  - `harness/README.md` (an S3 section).
- Create:
  - `harness/config/prompts/fail_loudly.md` (off by default);
  - `harness/config/prompts/scope.md` (off by default);
  - `harness/bench/plans/s2-config.sets`, `harness/bench/plans/s3-qwen.toml`, `harness/bench/plans/s3-gemma.toml`, `harness/bench/plans/smoke.toml`;
  - `harness/docs/decisions/010-context-trim-then-summary.md`, `011-failure-text-blocks-verification.md`, `012-edit-time-scope-check.md`, `013-only-the-model-on-the-pod.md`, `014-s3-measurement-arms.md`.
- Test: `harness/crates/lm-core/tests/config.rs` (the shipped config loads, every S3 switch is on, and both fallback prompt files exist and are not in `prompt_rules`)

**Interfaces:**
- Produces:
  - **`fail_loudly.md`** (Zach's fallback for call 3): `When you check code with your own script, let failures fail: use bare assert statements and do not catch the exceptions they raise, so a failing check exits non-zero.`
  - **`scope.md`** (the fallback for call 4): `Change only what the goal asks for. If you notice other problems, mention them in your answer instead of fixing them.`
  - **`s2-config.sets`:**
    - `context.enabled=false`
    - `guards.read_before_edit=false`
    - `guards.scope=false`
    - `guards.failure_markers=[]`
    - `tools=["read_file","write_file","edit_file","list_dir","glob","grep","shell","run_tests","web_search","web_fetch"]`
  - **`s3-qwen.toml`** (model `qwen38-27b`). The arms:
    - `s3-qwen-on`: g1, g3, g4, g5, g2, e1;
    - `s3-qwen-g2-rule-only`: g2, with `guards.citations=false`;
    - `s3-qwen-g2-guard-only`: g2, with `prompt_rules=[]`;
    - `s3-qwen-g2-neither`: g2, with both;
    - optional `s3-qwen-s2config`: g1, g3, g4, g5, e1, with `sets_file = "s2-config.sets"`.
    - Goal order puts e1 last.
  - **`s3-gemma.toml`** (model `gemma4-26b-a4b`). The arms:
    - `s3-gemma-on`: g1, g3, g4, g5, g2;
    - optional `s3-gemma-g2-rule-only`, `-guard-only` and `-neither`.
    - g2 is last, so the optional 2x2 runs last.
  - **`smoke.toml`** (model `claude-code-haiku`, 1 trial). The arms:
    - `smoke-on`: g1, g2, g3, g4, g5;
    - `smoke-s2config`: g1;
    - `smoke-trim`: g2, with `context.compact_at=0.02` and `context.compact_to=0.01`, which forces stage 1;
    - `smoke-summary`: g2, with the same plus `context.keep_recent=50`, which forces stage 2.
  - **Decisions 010-014:** each holds the question, the options, Zach's pick in his words, the harness evidence (DeepSeek, prime-agent, Claude Code, with cites from the study reports), both independent views, and `Measurement: pending the S3 run`. 011 and 012 also say what "it fails" means and what the fallback is. 014 lists the optional arms with their cost.
  - **The README's S3 section:**
    - what S3 adds;
    - the local SearXNG commands;
    - the pod commands (create, setup, tunnel);
    - `caffeinate -i bash -c '...'` around each matrix run, so the Mac stays awake;
    - the two `matrix` commands with the model swap between them;
    - blind judging;
    - `effects`;
    - the results table with S3 rows marked pending.

- [ ] **Step 1:** Write the config test, then the files above. Run the checks. Expected: PASS.
- [ ] **Step 2:** Smoke run on Zach's plan (headless `claude -p` with the scrubbed environment), with `caffeinate`: `python bench/run.py matrix bench/plans/smoke.toml --runs-dir <scratch> --date <today>`. Expected:
  - every arm finishes;
  - the g2 trials pass the canary and show `searches > 0`;
  - `smoke-trim` logs a `trim` compaction event;
  - `smoke-summary` logs a `summary` event;
  - nothing aborts.
  `claude_cli` ignores the summary call's overrides (Task 6), so the summary text itself only shows that the path runs. Record anything else odd in the ledger.
- [ ] **Step 3:** Run an e1 plumbing trial on Zach's plan: `python bench/run.py run --harness labmate --model claude-code-haiku --goals e1 --trials 1 --out <scratch>`. Expected:
  - the trial runs to its end without a harness error;
  - the trace shows `find_symbol` or `read_symbol` and a cargo `run_tests` call;
  - the check runs.
  A pass is not required.
- [ ] **Step 4:** Commit: `harness: S3 config, decisions 010-014 and run plans`.
- [ ] **Step 5:** **STOP. No pod spend in this plan.** Give Zach the S3 run's projection:
  - the base arms;
  - each optional arm (`s3-qwen-s2config`, the Gemma g2 2x2) with its added hours and cost at $0.69 and $1.09/h;
  - the hard stop;
  - and ask which optional arms to run. His go and his arm choice are the only way into the pod run.
