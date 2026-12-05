# Labmate Rust harness, stage S2: implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add the stage-2 guards to the harness:
- a `run_tests` tool with structured results;
- verification, deliverable, research and citation guards;
- loop detection;
- honest "blocked" endings.

Each guard can be switched from config. The benchmark gains what's needed to measure the guards on and off. The plan stops before the S2 pod run.

**Architecture:**
- Guards are deterministic code in a new `lm-core` module, `guards.rs`, and never call the model.
- `Guards` sees every tool call and its result, and it judges every final answer: both a `finish` call and a text-only reply.
- Tools report machine-readable facts (exit code, test pass) in a new `ToolOutput.meta` field, so guards never parse display text.
- Guards and prompt rules live in `harness.toml`. `labmate run --set KEY=VALUE` overrides them per run, which gives the benchmark its on/off arms without a rebuild.

**Tech Stack:**
- Rust 1.99 stable, with the existing workspace crates.
- New dependency: `quick-xml`, to read pytest's JUnit XML in `run_tests`.
- `regex` is already a dependency.
- Bench: Python 3.12, pytest.

**Spec:** `docs/superpowers/specs/2026-12-04-rust-harness-design.md`, sections "Guards (stage 2)", "Stages" and "The benchmark". The spec says guards are measured on and off. Zach's four S2 calls (2026-12-05) amend it; each picked the recommended option:
1. **Verification** counts a passing `run_tests`, or a `shell` run of the edited code ("Test tool or real run").
2. **g2** gets a citation prompt rule plus a citation guard, each with its own switch ("Prompt rule + guard").
3. **The S2 run** is Qwen g1-g5 with guards on, Gemma 4 26B-A4B g1-g5 with guards off and on (pulled forward from S3), and a Qwen g2-only 2×2 that splits the prompt rule from the guard ("Qwen + Gemma + g2 split").
4. **The pod-side backstop** tests its own authorization and refuses loudly; the Mac timer stays the line ("Mac timer; pod side honest").

The S1 evidence behind these is in the S0-S1 ledger and the rulings list (R37-R40).

**Still parked, not in S2:**
- `fake_claude` multi-line env names and the theoretical pgid-reuse window (R32, cosmetic);
- the missing test for `claude_cli`'s no-tools prompt branch (Task 13b);
- the backstop's 5-attempt and `timeout` branch tests, and listing stderr in UNKNOWN messages (R35);
- the pod test file's ~85 s runtime;
- M6 (reasoning echo, S6), M7 (chat UX), M8 (Windows quoting), M9 (with the first e1 run), M12 (trace model name), M13 (squash before any push, Zach's call).

## Global Constraints

- **Location:** all code under `harness/` in the `labmate-rs` worktree (`/Users/zachstallbohm/Work/Labmate/.claude/worktrees/labmate-rs`). The old Python harness (`services/`, `eval/`, `infrastructure/`) is never modified.
- **Guards never call the model.** Each guard is a check on this run's own tool calls, the files in the workspace, and the answer text. No extra requests and no token spend beyond the model's own turn after a refusal.
- **Every guard and the citation prompt rule can be switched in `harness.toml`, and per run with `--set`.** Defaults in `harness/config/harness.toml`: everything on. `guards.enabled = false` turns every guard off.
- **A text-only final reply goes through the same guards as `finish`.** No guard may be skipped by answering without a tool call.
- **Every guard action is logged** as a `guard` event with `{guard, action, message}`, where `action` is `refuse`, `block`, `nudge` or `stop`. It is also counted in `RunStats.guard_refusals`.
- **Every model request still sets an explicit thinking control and `max_tokens`.** Unchanged from S1.
- **No Claude API:** no Anthropic API key and no per-token billing anywhere. Plumbing smoke runs use `claude -p` on Zach's plan with the CLAUDE*/ANTHROPIC_* environment scrubbed.
- **Fixed pod server settings:** unchanged from S1 (`bench/pod/serve.sh`).
- **Benchmark rules:** unchanged from S1:
  - 5 trials per goal;
  - 600 s cap per goal;
  - a fresh process and fresh fixtures every trial.
- **Spend:** nothing in this plan rents a pod. The S2 run happens only after Zach's go, with its projection and a hard stop.
- **Read-only material:**
  - Never run anything from `~/Work/prime-agent` or `~/Work/deepseek-harness`.
  - Never run any git command in `~/Work/optcg-ai`.
- **Commits:**
  - Stage by exact path.
  - `git -c user.email=7896387+Satokaheni@users.noreply.github.com commit`.
  - The message ends with a blank line and a `Co-Authored-By:` line naming the model that wrote the commit (R10).
  - Never push. Never `git stash`. Never `git add -f`. Never commit `.superpowers/`.
- **Checks before each commit** (from `harness/`):
  - `cargo fmt --all -- --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace`
  - for bench or pod changes: `python -m pytest bench/tests -q`
  - `pre-commit run --files <changed files>`

## Review Focus

1. **A guard firing on a goal it shouldn't.** g3's prompt says "research paper" but names an output file. It must never count as a research goal. Test: Task 5 `research_guards_ignore_g3_prompt`.
2. **Answering in plain text to dodge a guard.** A text-only reply after an unverified edit is refused exactly like `finish`. Test: Task 4 `text_only_answer_goes_through_guards`.
3. **A verification guard that never lets go.** The model can't verify, for example because there's no interpreter. The run ends `blocked` after `max_refusals`, keeps the model's answer marked unverified, and doesn't burn the iteration budget. Test: Task 4 `unverifiable_edit_ends_blocked_after_max_refusals`.
4. **`run_tests` on a workspace with no tests, or without pytest.** That is a clear "not a pass", never `passed: true`. Tests: Task 2 `pytest_with_no_tests_is_not_a_pass`, `missing_pytest_is_reported`.
5. **Loop detection on legitimate polling.** The same call with a changing result is not a loop. Test: Task 6 `same_call_with_changing_result_is_not_a_loop`.

---

### Task 1: Tool results carry machine-readable facts

**Files:**
- Modify: `harness/crates/lm-tools/src/lib.rs` (`ToolOutput`)
- Modify: `harness/crates/lm-tools/src/shell.rs`: set `meta`; move process spawning and capture into a reusable helper.
- Create: `harness/crates/lm-tools/src/process.rs`
- Test: `harness/crates/lm-tools/tests/shell.rs`

**Interfaces:**
- Produces:
  - `pub struct ToolOutput { pub content: String, pub is_error: bool, pub meta: serde_json::Value }`. `meta` is `Value::Null` unless a tool sets it.
  - `ToolOutput::with_meta(self, meta: Value) -> ToolOutput`.
  - Shell sets `meta = {"exit_code": <i64 or null>, "timed_out": <bool>}`; null means killed or no code.
  - `pub(crate) async fn run_captured(cmd: tokio::process::Command, ctx: &ToolCtx, timeout: Duration) -> Captured`, in `process.rs`.
  - `pub(crate) struct Captured { pub exit_code: Option<i32>, pub timed_out: bool, pub cancelled: bool, pub stdout: String, pub stderr: String }`. Its head-and-tail capture and process-group kill are exactly today's `Shell` behaviour, moved.
  - `Shell` then renders its result from `Captured` with the same text as today.

- [ ] **Step 1:** Write the failing tests in `tests/shell.rs`:
  - `shell_meta_reports_exit_code`: `exit 3` gives `meta == json!({"exit_code": 3, "timed_out": false})` and `is_error == false`.
  - `shell_meta_reports_timeout`: `sleep 5` with `timeout_s: 1` gives `meta["timed_out"] == true` and `meta["exit_code"].is_null()`.
- [ ] **Step 2:** Run `cargo test -p lm-tools --test shell`. Expected: FAIL (no field `meta`).
- [ ] **Step 3:** Add `meta`, `with_meta` and `process.rs`, and move the spawn-and-capture code out of `shell.rs` without changing its behaviour. Every existing shell test must still pass unchanged.
  - The shell description also gains the sentence `Background processes started by the command are killed when it returns.`. This closes R32's parked minor; today's process-group kill already does this.
- [ ] **Step 4:** Run the checks in Global Constraints. Expected: PASS.
- [ ] **Step 5:** Commit: `harness: tool results carry machine-readable meta; shell reports its exit code`.

### Task 2: The `run_tests` tool

**Files:**
- Create: `harness/crates/lm-tools/src/run_tests.rs`
- Modify: `harness/crates/lm-tools/src/lib.rs` (register it as `"run_tests"`, add it to `BUILTIN_NAMES`), `harness/crates/lm-tools/Cargo.toml` (`quick-xml`), `harness/config/harness.toml` (add `"run_tests"` to `tools`, after `"shell"`)
- Test: `harness/crates/lm-tools/tests/run_tests.rs`, with fixtures under `harness/crates/lm-tools/tests/fixtures/run_tests/` (a tiny pytest project with one passing and one failing test, and a tiny Cargo crate with one failing test and one compile error variant)

**Interfaces:**
- Consumes: `run_captured`, `Captured` and `ToolOutput::with_meta` from Task 1.
- Produces the tool `run_tests`.
  - Arguments:
    - `path` (string, optional, default `"."`): a directory or test file inside the workspace;
    - `runner` (`"auto"`, `"pytest"` or `"cargo"`, default `"auto"`);
    - `filter` (string, optional): a pytest `-k` expression or a cargo test name filter;
    - `timeout_s` (integer, optional, 1-1800, default the configured shell timeout).
  - `auto` picks `cargo` when `path` or one of its parents inside the workspace has a `Cargo.toml`, and `pytest` otherwise.
  - `meta`: `{"runner": "pytest" | "cargo", "passed": bool, "total": u64, "failed": u64, "errors": u64, "compile_errors": u64, "exit_code": i64 | null, "timed_out": bool}`.
  - `passed` is true only when the runner exited 0, at least one test ran, and `failed + errors + compile_errors == 0`.
- **pytest:**
  - Command: `python3 -m pytest <path> -q -p no:cacheprovider --junitxml=<tempfile> [-k filter]`, or `python` on Windows.
  - Counts and failures come from the JUnit XML: each failing `testcase`'s `file`, `line`, `name` and the first line of its `failure` or `error` message.
  - pytest's exit code 5 means "no tests collected".
- **cargo:**
  - Command: `cargo test --no-fail-fast --message-format=json [filter]`, run in the crate directory.
  - Compile errors come from the JSON `compiler-message` records with level `error`: the primary span's `file:line:column` and the message.
  - Test results come from libtest's text lines on stdout: `test <name> ... ok|FAILED|ignored`, the `test result:` summary, and each `---- <name> stdout ----` section's `panicked at <file>:<line>:<col>:` and the message line after it.
- **Content:** one summary line, then up to 10 failure lines `- <file>:<line> <test>: <message>`, capped by `result_chars`. The summary lines, verbatim:
  - `PASSED: <n> tests (<runner>)`
  - `FAILED: <failed+errors> of <total> tests (<runner>)`
  - `COMPILE ERROR: <k> errors (cargo)`
  - `NO TESTS: <runner> found no tests in <path>`
  - `TIMED OUT after <s> s (<runner>)`
- **Errors:** if `python3 -m pytest` can't import pytest, or `cargo` isn't on PATH, the result is `is_error: true` with content `pytest is not installed for python3` or `cargo is not on PATH`.

- [ ] **Step 1:** Write the failing tests:
  - `pytest_pass_and_fail_are_summarised`: the fixture project gives `meta["passed"] == false`, `meta["total"] == 2` and `meta["failed"] == 1`. The content starts `FAILED: 1 of 2 tests (pytest)` and has a line containing `test_bad.py:` with the failing line number.
  - `pytest_with_no_tests_is_not_a_pass`: an empty directory gives `meta["passed"] == false` and content starting with `NO TESTS:`.
  - `missing_pytest_is_reported`: PATH points at a temp dir holding a fake `python3` that exits 1 printing `No module named pytest`. The result has `is_error == true` and content `pytest is not installed for python3`.
  - `cargo_test_failure_has_file_and_line`: the fixture crate gives `meta["failed"] == 1`, and the content has `src/lib.rs:<line>`. Skip with a message if `cargo` is absent.
  - `cargo_compile_error_is_reported`: the compile-error variant gives `meta["compile_errors"] >= 1` and content starting `COMPILE ERROR:`.
  - `run_tests_timeout_kills_the_run`: a pytest test that sleeps 30 s, with `timeout_s: 2`, gives `meta["timed_out"] == true` and returns within 10 s.
  - `path_outside_workspace_is_refused`: `path: "../x"` gives `is_error == true`.
- [ ] **Step 2:** Run `cargo test -p lm-tools --test run_tests`. Expected: FAIL (unknown tool).
- [ ] **Step 3:** Implement `run_tests.rs` and register it. The tool description, verbatim: `Run the project's tests (pytest, or cargo test for Rust) and get a short structured summary: pass/fail counts and each failure with file:line. Prefer this over shell for running tests.`
- [ ] **Step 4:** Run the checks in Global Constraints. The `registry` test that lists `BUILTIN_NAMES` gains `run_tests`. Expected: PASS.
- [ ] **Step 5:** Commit: `harness: run_tests tool with structured pytest and cargo results`.

### Task 3: Guard config, prompt rules and `--set`

**Files:**
- Modify: `harness/crates/lm-core/src/config.rs`, `harness/crates/lm-cli/src/run.rs` (`Common`, `setup`), `harness/config/harness.toml`
- Create: `harness/config/prompts/cite_sources.md`
- Test: `harness/crates/lm-core/tests/config.rs`, `harness/crates/lm-cli/tests/cli.rs`

**Interfaces:**
- Produces:
  - `HarnessConfig` gains `#[serde(default)] pub guards: GuardConfig` and `#[serde(default)] pub prompt_rules: Vec<PathBuf>`.
  - `pub struct GuardConfig { pub enabled: bool, pub verification: bool, pub deliverable: bool, pub research: bool, pub citations: bool, pub loop_detection: bool, pub max_refusals: u32, pub loop_repeat: u32, pub research_patterns: Vec<String> }`, with `#[serde(default, deny_unknown_fields)]`.
    - Defaults: every flag `true`, `max_refusals = 2`, `loop_repeat = 3`.
    - Default `research_patterns`: `["(?i)\\b(research|literature|papers?|sources?|summari[sz]e|recommend)"]`.
  - `pub fn load_harness_with(dir: &Path, sets: &[String]) -> Result<HarnessConfig, ConfigError>`.
    - It reads `harness.toml` as a `toml::Table`. It applies each `KEY=VALUE` (a dotted key path; the value is parsed as a TOML value with `toml::from_str(&format!("v = {VALUE}"))`), then deserializes.
    - A malformed `--set`, or a key that doesn't exist after merging, is a `ConfigError` naming the setting. `deny_unknown_fields` catches the unknown key.
    - `load_harness(dir)` becomes `load_harness_with(dir, &[])`.
    - A `research_patterns` entry that isn't a valid regex is a `ConfigError` naming the pattern. Test: `bad_research_pattern_is_config_error`, with `["guards.research_patterns=['(']"]`.
  - `Common` gains `#[arg(long = "set", value_name = "KEY=VALUE")] pub sets: Vec<String>`. It is used by both `run` and `chat`.
  - `setup` appends each `prompt_rules` file (relative to the config dir), in order, to the system prompt, separated by a blank line. A missing file is exit 2 with `cannot read <path>`.
  - The config hash already includes `{cfg:?}` and the prompt text, so guards, sets and rules reach it with no change. Task 3's test proves it.
- `harness/config/harness.toml` gains:
  ```toml
  prompt_rules = ["prompts/cite_sources.md"]

  [guards]
  enabled = true
  verification = true
  deliverable = true
  research = true
  citations = true
  loop_detection = true
  max_refusals = 2
  loop_repeat = 3
  ```
- `prompts/cite_sources.md`, verbatim: `When you answer from web sources, cite them: put the URL of the page that supports each finding next to it, and leave out claims you cannot tie to a source you read.`

- [ ] **Step 1:** Write the failing tests:
  - `guards_default_on_when_table_missing`: a `harness.toml` with no `[guards]` gives every flag `true`, `max_refusals == 2` and `loop_repeat == 3`.
  - `set_overrides_nested_guard_flag`: `["guards.citations=false"]` gives `cfg.guards.citations == false` with the others unchanged.
  - `set_replaces_prompt_rules_with_empty_list`: `["prompt_rules=[]"]` gives `cfg.prompt_rules.is_empty()`.
  - `set_with_unknown_key_is_config_error`: `["guards.nope=true"]` gives an `Err` whose message contains `nope`.
  - `set_without_equals_is_config_error`: `["guards.citations"]` gives an `Err`.
  - In `cli.rs`, `prompt_rule_is_appended_and_changes_config_hash`: run against a mock model twice, with and without `--set prompt_rules=[]`. The first system message ends with the `cite_sources.md` text only in the first run, and the two sessions' `config_hash` differ.
- [ ] **Step 2:** Run `cargo test -p lm-core --test config` and `cargo test -p lm-cli --test cli`. Expected: FAIL.
- [ ] **Step 3:** Implement as in Interfaces.
- [ ] **Step 4:** Run the checks in Global Constraints. Expected: PASS.
- [ ] **Step 5:** Commit: `harness: guard config, prompt rules and --set overrides`.

### Task 4: The guard framework, the verification guard and honest blocked endings

**Files:**
- Create: `harness/crates/lm-core/src/guards.rs`
- Modify: `harness/crates/lm-core/src/agent.rs`, `harness/crates/lm-core/src/lib.rs`, `harness/crates/lm-store/src/lib.rs` (`EventKind::Guard` with string `"guard"`), `harness/crates/lm-cli/src/run.rs` (`result_json` gains `"guard_refusals"`), `harness/crates/lm-cli/src/trace.rs` (print guard events)
- Test: `harness/crates/lm-core/tests/guards.rs` (unit-level, `Guards` alone), `harness/crates/lm-core/tests/agent.rs` (loop wiring)

**Interfaces:**
- Consumes: `ToolOutput.meta` (Task 1), `run_tests` meta (Task 2), `GuardConfig` (Task 3).
- Produces, in `guards.rs`:
  - `pub struct Guards`.
  - `Guards::new(cfg: &GuardConfig, goal: &str, workspace: &Path) -> Guards`.
  - `Guards::observe(&mut self, name: &str, args: &Value, out: &ToolOutput) -> Option<LoopSignal>`. Task 6 fills in the loop signal; here it always returns `None`.
  - `Guards::check_finish(&mut self, answer: &str) -> Verdict`.
  - `pub enum Verdict { Allow, Refuse { guard: &'static str, message: String }, Block { guard: &'static str, reason: String } }`.
  - `pub enum LoopSignal { Nudge(String), Stop(String) }`.
  - `pub const CODE_EXTENSIONS: &[&str] = &["py", "rs", "ts", "tsx", "js", "jsx", "go", "java", "cs", "c", "h", "cc", "cpp", "hpp", "rb", "sh"];`
  - With `cfg.enabled == false`, `observe` returns `None` and `check_finish` returns `Allow` always.
- **The verification rule:**
  - A *code edit* is a successful (`!is_error`) `write_file` or `edit_file` whose `path` argument has an extension in `CODE_EXTENSIONS`. Each code edit clears "verified" and adds the path to the edited set.
  - *Verified* becomes true on either of these, after the last code edit:
    - a `run_tests` result with `meta.passed == true`;
    - a `shell` result with `meta.exit_code == 0` whose `command` either:
      - matches a test runner: `(?i)\b(pytest|unittest|cargo\s+test|go\s+test|npm\s+test|dotnet\s+test)\b`; or
      - runs an interpreter (`(?i)\b(python3?|node|ruby|cargo\s+run|go\s+run|bash|sh)\b`) and names an edited file. "Names" means the file name, or its stem as a whole word: `ab_buggy` for `ab_buggy.py`.
  - `cat ab_buggy.py` does not verify: no interpreter. `python3 -c "import ab_buggy"` does. That weakness is accepted, per Zach's pick.
  - `check_finish` with an unverified edit, while refusals stay under `max_refusals`, gives `Refuse` with this message (`<files>` comma-separated, as given):
    `Not finished: you edited <files>, but no test run or run of the edited code has passed since the last edit. Run the tests (run_tests) or run the edited code, then finish. If it cannot be verified, finish again and say so; the run will then end as blocked.`
  - At `max_refusals`, it gives `Block { reason: "code edits never verified: <files>" }`.
- **Agent wiring (`agent.rs`):**
  - Build `Guards` at goal start.
  - Call `observe` after every tool result except `finish`.
  - On a valid `finish` and on a text-only reply, call `check_finish`:
    - `Allow`: end `done`, as today.
    - `Refuse`:
      - for `finish`, the tool result is the refusal message with `is_error: true`;
      - for a text-only reply, push the message as a user message;
      - either way, log `guard` with `action: "refuse"`, increment `RunStats.guard_refusals`, and continue the loop.
      - A refusal is not counted in `failed_tool_calls`.
    - `Block`: log `guard` with `action: "block"` and end `blocked`. The answer is `blocked_answer(reason, …)` followed by a blank line and `The model's last answer (not verified): <answer>`.
  - `RunStats` gains `pub guard_refusals: u32`. The `end` event's stats and `--json` output include it.

- [ ] **Step 1:** Write the failing tests.

  In `tests/guards.rs`, with an in-memory sequence of `observe` calls:
  - `edit_then_passing_run_tests_allows_finish`
  - `edit_then_shell_python_naming_file_allows_finish`: the command is `python3 - <<'EOF'\nfrom ab_buggy import average\nEOF`.
  - `edit_then_cat_does_not_verify`
  - `edit_after_verification_needs_new_verification`
  - `non_code_edit_needs_no_verification`: a `write_file` of `skeleton.tex`.
  - `failing_run_tests_does_not_verify`
  - `disabled_guards_always_allow`

  In `tests/agent.rs`, with `FakeModel`:
  - `unverified_finish_is_refused_then_verified_finish_is_done`: script `write_file(a.py)`, `finish`, `shell(python3 a.py)` (exit 0), `finish`. Expect status `done`, `guard_refusals == 1`, and the refused `finish` result containing `Not finished:`.
  - `text_only_answer_goes_through_guards`: the same, with the first finish replaced by a text-only reply. The next request's last message is a user message starting `Not finished:`.
  - `unverifiable_edit_ends_blocked_after_max_refusals`: script `write_file(a.py)`, then `finish` three times. Expect status `blocked`, `guard_refusals == 2`, an answer containing `code edits never verified: a.py` and `not verified`, and exactly 4 model calls.
  - `guard_events_are_logged`: the store has a `guard` event with `action == "refuse"`.
- [ ] **Step 2:** Run `cargo test -p lm-core`. Expected: FAIL.
- [ ] **Step 3:** Implement `guards.rs` and the wiring. Every existing agent test must pass unchanged, since none of them edit a code file.
- [ ] **Step 4:** Run the checks in Global Constraints. Expected: PASS.
- [ ] **Step 5:** Commit: `harness: guards framework, verification guard, honest blocked endings`.

### Task 5: The deliverable, research and citation guards

**Files:**
- Modify: `harness/crates/lm-core/src/guards.rs`
- Test: `harness/crates/lm-core/tests/guards.rs`

**Interfaces:**
- Consumes: `Guards`, `Verdict` (Task 4); `GuardConfig.research_patterns` (Task 3).
- Produces:
  - `pub const DELIVERABLE_EXTENSIONS: &[&str]`: `CODE_EXTENSIONS` plus `["tex", "md", "txt", "json", "csv", "toml", "yaml", "yml", "html", "bib", "ipynb"]`.
  - `pub fn file_mentions(goal: &str) -> Vec<String>`: tokens in the goal that look like a path ending in a `DELIVERABLE_EXTENSIONS` extension, excluding anything with `://`.
  - `pub fn is_research_goal(goal: &str, patterns: &[Regex]) -> bool`: true when `file_mentions(goal)` is empty and the goal either contains `?` or matches a pattern.
  - `pub fn answer_urls(text: &str) -> Vec<String>`: normalized URLs in the text.
    - It finds `https?://…` URLs and bare `domain.tld/path` links. A bare link must have a `/path` and must not be preceded by `@`, `/` or `.`.
    - Normalizing lowercases the host and strips the scheme, a leading `www.`, and trailing `/.,;:)]`.
    - The same rule is used by the bench's widened g2 check (Task 8).
- **Deliverable:**
  - At `Guards::new`, the *expected outputs* are the `file_mentions` that resolve inside the workspace and don't exist yet.
  - At `check_finish`, if any expected output doesn't exist or is empty, and this guard hasn't refused before, it gives `Refuse`: `Not finished: the goal asks for <path>, which does not exist yet (or is empty). Write it, or explain in your answer why not, then finish.`
  - It refuses at most once.
- **Research (fetched nothing):** for a research goal with no successful `web_fetch` and no `web_search` that returned results, it refuses once: `Not finished: this is a research question, but no source was fetched. Search for and read sources before answering, or say in your answer why none are needed.`
- **Citations:**
  - Applies when the goal is a research goal or the run used `web_search` or `web_fetch`.
  - *Seen URLs* are every successful `web_fetch` `url` argument plus every URL in a `web_search` result's content.
  - It counts the answer's URLs that match a seen URL: equal after normalizing, or one a prefix of the other.
  - With fewer than 2, it refuses once: `Not finished: cite your sources. Put the URL of the page that supports each finding next to it, and leave out claims you cannot tie to a source you read. Your answer cites <n> of the pages this run fetched or found.`
- **Order:** guards are checked in the order verification, deliverable, research, citations. The first that refuses or blocks wins.

- [ ] **Step 1:** Write the failing tests in `tests/guards.rs`:
  - `research_guards_ignore_g3_prompt`: the exact g3 prompt from `harness/bench/labbench/goals.toml`, with `{ws}` set to a temp dir, gives `is_research_goal == false`, and `file_mentions` gives exactly one entry ending in `skeleton.tex`.
  - `g2_prompt_is_research`: the exact g2 prompt gives `true`.
  - `code_goal_is_not_research`: the g1 prompt gives `false`.
  - `missing_deliverable_is_refused_once`: the g3 prompt, finished with no file written, gives `Refuse`, then `Allow` on the second finish.
  - `written_deliverable_allows_finish`
  - `research_without_fetch_is_refused_once`
  - `citations_count_only_seen_urls`: seen `https://arxiv.org/abs/2306.05685` and `https://www.nature.com/articles/s42256-025-01169-6`.
    - An answer citing `arxiv.org/abs/2306.05685` and `nature.com/articles/s42256-025-01169-6/` gives `Allow`.
    - An answer citing one seen URL plus `https://example.com/made-up` gives `Refuse`, with a message containing `cites 1 of`.
  - `answer_urls_rules`:
    - `answer_urls("see arxiv.org/abs/2306.05685, and https://x.org/a.")` gives `["arxiv.org/abs/2306.05685", "x.org/a"]`;
    - `answer_urls("arXiv:2406.12624 and ab_buggy.py and user@host.com/x")` gives `[]`.
- [ ] **Step 2:** Run `cargo test -p lm-core --test guards`. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run the checks in Global Constraints. Expected: PASS.
- [ ] **Step 5:** Commit: `harness: deliverable, research and citation guards`.

### Task 6: Loop detection

**Files:**
- Modify: `harness/crates/lm-core/src/guards.rs` (`observe`), `harness/crates/lm-core/src/agent.rs`
- Test: `harness/crates/lm-core/tests/guards.rs`, `harness/crates/lm-core/tests/agent.rs`

**Interfaces:**
- Produces:
  - The *signature* is `(name, args serialized with sorted keys, hash of out.content)`. `serde_json::Value`'s default map is a `BTreeMap`, so `to_string` is canonical.
  - When a signature's count in this goal reaches `loop_repeat`, `observe` returns `Nudge`: `You have called <name> with the same arguments <n> times and got the same result each time. Try a different approach, or finish with what you have.`
  - When it passes `loop_repeat`, `observe` returns `Stop`: `loop: <name> repeated <n> times with the same result`.
- **Agent wiring:**
  - A `Nudge` is pushed as one user message after all of that turn's tool results, never between them, and logged as `guard` with `action: "nudge"`.
  - A `Stop` pads the turn's remaining calls (as `pad_unrun` does) and ends `blocked` with that reason, logged as `action: "stop"`.
  - With `cfg.loop_detection == false`, there are no signals.

- [ ] **Step 1:** Write the failing tests:
  - `third_identical_call_nudges_fourth_stops`, in `guards.rs`, with `loop_repeat == 3`.
  - `same_call_with_changing_result_is_not_a_loop`: three `shell("date")` calls with different contents give no signal.
  - `loop_stop_ends_blocked_with_reason`, in `agent.rs`: `FakeModel::repeating` a `read_file(a.txt)` call on an unchanging file. Expect status `blocked`, an answer containing `loop: read_file repeated 4 times`, and the nudge text present in the 4th request as a user message.
- [ ] **Step 2:** Run `cargo test -p lm-core`. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run the checks in Global Constraints. Expected: PASS.
- [ ] **Step 5:** Commit: `harness: loop detection nudges, then stops`.

### Task 7: Stream error objects end the call with the server's message (parked M11)

**Files:**
- Modify: `harness/crates/lm-model/src/error.rs`, `harness/crates/lm-model/src/openai.rs`
- Test: `harness/crates/lm-model/tests/openai.rs`

**Interfaces:**
- Produces: a new variant `ModelError::Stream { message: String }`, displayed as `model server reported an error mid-stream: {message}`.
  - An SSE `data:` JSON object with a top-level `error` gives this variant: the `error.message` string, or the whole object's text if there's no message.
  - It is terminal and not retried: it is the server's deliberate answer, as with context overflow.

- [ ] **Step 1:** Write the failing test `stream_error_object_is_terminal_with_message`.
  - Setup: wiremock serves `data: {"error":{"code":400,"message":"the request exceeds the available context size","type":"exceed_context_size_error"}}\n\n`.
  - Asserts:
    - `Err(ModelError::Stream { message })` with `message` containing `exceeds the available context size`;
    - exactly 1 request received.
- [ ] **Step 2:** Run `cargo test -p lm-model --test openai`. Expected: FAIL (today it retries as "bad stream chunk" or "ended without [DONE]").
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run the checks in Global Constraints. Expected: PASS.
- [ ] **Step 5:** Commit: `harness: a stream error object ends the call with the server's message`.

### Task 8: Benchmark: guard arms, a widened g2 URL check, safe candidate checks, honest run headers

**Files:**
- Modify:
  - `harness/bench/run.py` and `harness/bench/labbench/runner.py`: `--set`, `aborted`, exit code;
  - `harness/bench/labbench/checks.py`: the g2 URLs (R40) and candidate checks in a subprocess (parked M2);
  - `harness/bench/labbench/stats.py`: a `refusals` column and the `aborted` and `sets` header lines.
- Test: `harness/bench/tests/test_checks.py`, `harness/bench/tests/test_runner.py`, `harness/bench/tests/test_stats.py` (or the existing files that hold these areas)

**Interfaces:**
- **`run.py run --set KEY=VALUE`** (repeatable, `--harness labmate` only; with any other harness it is a usage error):
  - each one is passed through as `--set KEY=VALUE` to every trial;
  - they're recorded as `meta["sets"]`, a list in the given order;
  - `summarize` prints a `sets: …` line when it's non-empty.
- **The g2 check counts URLs with the same rule as Task 5's `answer_urls`:** scheme URLs plus bare `domain.tld/path` links, normalized and de-duplicated. arXiv ids don't count. `_check_g2` keeps its output keys.
- **Candidate checks for g1, g4 and g5:**
  - They run in a subprocess, `python3 -I` on a small check script, with a 10 s timeout.
  - A timeout or crash gives `pass: false` with `check_error: "candidate timed out"` or `"candidate crashed: <last line>"`.
  - The predicates and their values are unchanged.
- **Honest run headers:**
  - `meta["aborted"]` is set on a model-error stop (already) and on KeyboardInterrupt (`"interrupted"`).
  - `summarize` prints `ABORTED: <reason>` under the header.
  - `run.py run` exits 1 when the run was aborted.
- **`summarize` gains a `refusals` column:** the sum of `harness.guard_refusals` for the goal's trials, with a missing key counting as 0.

- [ ] **Step 1:** Write the failing tests:
  - `g2_counts_bare_links_not_arxiv_ids`, using S1 trial 3's three bare links (`arxiv.org/abs/2306.05685`, `arxiv.org/abs/2510.27106`, `nature.com/articles/s42256-025-01169-6`): `n_urls == 3`. `arXiv:2406.12624 arXiv:2404.13076` gives `n_urls == 0`.
  - `looping_candidate_fails_check_within_timeout`: `ab_buggy.py` replaced by `while True: pass` gives `pass is False` within 15 s, and `check_error == "candidate timed out"`.
  - `sets_are_passed_to_labmate_and_recorded`: a fake harness command echoes its argv into the result JSON. Both `--set` pairs reach the argv, and `meta["sets"]` matches.
  - `set_with_non_labmate_harness_is_usage_error`
  - `summarize_shows_aborted_and_sets`
  - `run_exits_nonzero_when_aborted`: a stub that always ends `model_error` gives exit 1.
  - `summarize_has_refusals_column`
- [ ] **Step 2:** Run `python -m pytest bench/tests -q`. Expected: the new tests FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run `python -m pytest bench/tests -q`. Every test passes.
- [ ] **Step 5:** Commit: `bench: --set guard arms, widened g2 URL check, candidate checks in a subprocess, aborted runs say so`.

### Task 9: Pod scripts: an honest pod-side backstop and the parked pod minors

**Files:**
- Modify: `harness/bench/pod/setup.sh`, `harness/bench/pod/create_pod.sh`, `harness/bench/tests/test_pod_scripts.py`

**Interfaces:**
- **`setup.sh`, before arming the backstop:**
  - Run `timeout -k 5 30 runpodctl get pod "$RUNPOD_POD_ID"`.
  - It counts as *authorized* only if it exits 0 and its output contains no `Unauthorized` and no line starting `Error`.
  - If not authorized, print this to stderr, verbatim, and don't arm:
    `BACKSTOP NOT ARMED: runpodctl on this pod cannot read pod <id> (<first output line>). The Mac-side hard stop is the only timer.`
  - With `--backstop-only`, exit 65. Otherwise carry on with setup.
- **`create_pod.sh`'s backstop hint** becomes: `pod-side backstop: run setup.sh on the pod with BACKSTOP_MINUTES=<n> (it refuses loudly if the pod cannot authenticate)`.
- **Parked minors:**
  - `BACKSTOP_MINUTES` is read in base 10 (`$((10#$BACKSTOP_MINUTES * 60))`), so `08` works.
  - `BENCH_CREATE_TIMEOUT` is validated like `RUNPODCTL_CALL_TIMEOUT` (a positive integer, else 120).
  - The backstop's `timeout 60` becomes `timeout -k 10 60`.
  - The never-removed tests use `remove_fails` 999.
  - The R37 test unsets an inherited `PIP_BREAK_SYSTEM_PACKAGES` (`None` in its env).
- **The fake `runpodctl`:**
  - `get pod <id>` prints a headed listing holding that id when the pod is in the fake's list.
  - With `$FAKE_DIR/get_unauthorized` present, `get pod` prints `Error: Unauthorized` and exits 0, the worst case seen on the real pod.

- [ ] **Step 1:** Write the failing tests:
  - `test_setup_backstop_refuses_loudly_when_unauthorized` (`--backstop-only`): exit 65, `BACKSTOP NOT ARMED` in stderr, and no `pod delete` or `remove pod` call after the delay.
  - `test_setup_backstop_arms_when_authorized`: the existing delete test, with the pod listed.
  - `test_setup_backstop_minutes_with_leading_zero`: `BACKSTOP_MINUTES=08` arms with no arithmetic error.
  - `test_create_rejects_bad_create_timeout_value`: `BENCH_CREATE_TIMEOUT=0` uses 120. Check through the dry-run or a fake whose create hangs, whichever the existing tests support.
- [ ] **Step 2:** Run `python -m pytest bench/tests/test_pod_scripts.py -q`. Expected: the new tests FAIL.
- [ ] **Step 3:** Implement. Keep `/bin/bash` 3.2 compatibility.
- [ ] **Step 4:** Run `python -m pytest bench/tests -q`. Every test passes.
- [ ] **Step 5:** Commit: `bench: pod-side backstop refuses loudly without authorization; parked pod minors`.

### Task 10: Decisions, README, plumbing smoke run, and stop before spending

**Files:**
- Create:
  - `harness/docs/decisions/006-what-counts-as-verified.md`
  - `harness/docs/decisions/007-citations-prompt-rule-and-guard.md` (this includes R40's widened g2 URL check)
  - `harness/docs/decisions/008-s2-measurement-arms.md`
  - `harness/docs/decisions/009-pod-side-backstop.md`
- Modify: `harness/README.md`: guards and how to switch them, `run_tests`, `--set`, the S2 run commands.

**Interfaces:**
- Each decision file uses the 001-005 format:
  - title; date; question;
  - options with trade-offs;
  - Zach's pick and his words: the option labels he chose on 2026-12-05, quoted from this plan's Spec line;
  - the independent subagent view that agreed, with the counter-argument it gave;
  - measurement: "pending the S2 run" for 006-008, and for 009 the S1 evidence, quoted from rulings R38.

- [ ] **Step 1:** Write the four decision files and the README changes.
- [ ] **Step 2: Plumbing smoke run on Zach's plan** (no money). From `harness/`, after `cargo build --release`:
  ```
  python bench/run.py run --harness labmate --model claude-code-haiku --goals g1,g3,g4,g5 --trials 1 --plumbing --out bench/runs/smoke-s2-<date>
  ```
  - Expected:
    - every trial ends with a status and a trace;
    - `guard_refusals` is present in every row;
    - `labmate trace` shows any guard events.
  - Fix any plumbing bug test-first, then re-run once. At most 2 smoke runs in total; scrub the CLAUDE*/ANTHROPIC_* env.
- [ ] **Step 3:** Run every check in Global Constraints on the final tree. Paste the counts.
- [ ] **Step 4:** Commit: `harness: decisions 006-009, README for S2`.
- [ ] **Step 5: STOP.** Report to Zach:
  - the test counts;
  - the smoke results;
  - the S2 pod run plan and its projection.

  Don't run it without his go. The run plan, all on one pod with both GGUFs from `models.lock`:

  | Arm | Model | Goals | `--set` | Est. time |
  |---|---|---|---|---|
  | `s2-qwen-on` | qwen38-27b | g1-g5 ×5 | (defaults: all on) | ~20-25 min |
  | `s2-qwen-g2-rule-only` | qwen38-27b | g2 ×5 | `guards.citations=false` | ~10 min |
  | `s2-qwen-g2-guard-only` | qwen38-27b | g2 ×5 | `prompt_rules=[]` | ~10 min |
  | `s2-qwen-g2-neither` | qwen38-27b | g2 ×5 | `prompt_rules=[]`, `guards.citations=false` | ~10 min |
  | `s2-gemma-off` | gemma4-26b-a4b | g1-g5 ×5 | `guards.enabled=false`, `prompt_rules=[]` | ~25 min |
  | `s2-gemma-on` | gemma4-26b-a4b | g1-g5 ×5 | (defaults) | ~25 min |

  - The g2 2×2's fourth cell is `s2-qwen-on`'s g2 row.
  - Setup plus a model swap is about 15 min.
  - In total, about 2 pod-hours: about $1.40-2.20 at $0.69-1.09/h, with a 3 h hard stop (at most about $3.30).
