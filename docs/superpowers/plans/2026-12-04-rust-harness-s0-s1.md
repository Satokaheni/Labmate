# Labmate Rust harness, stages S0-S1: implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build the benchmark (S0) and a bare but complete Rust agent harness (S1) that runs every benchmark goal end to end, stopping before the first paid benchmark run on a pod.

**Architecture:**
- **The benchmark** is a small Python package under `harness/bench/`. It drives any harness through its command line, with fresh fixtures and a fresh process per trial.
- **The harness** is a Cargo workspace under `harness/`:
  - `lm-model`: model clients, either an OpenAI-compatible server (llama.cpp) or headless Claude Code (`claude -p` on Zach's existing plan, for plumbing tests);
  - `lm-store`: the SQLite event log;
  - `lm-tools`: the built-in tools;
  - `lm-core`: the agent loop;
  - `lm-cli`: the `labmate` binary.
- Prompts, models and limits live in config files, so experiments don't need a rebuild.

**Tech Stack:**
- Rust 1.99 (stable, Homebrew): `tokio`, `tokio-util` (`CancellationToken`), `reqwest` (rustls, streaming), `serde`/`serde_json`, `toml`, `rusqlite` (bundled), `thiserror`, `anyhow`, `clap`, `command-group` (tokio feature), `ignore`, `regex`, `html2text`.
- Rust tests: `wiremock`, `assert_cmd`, `tempfile`.
- Bench: Python 3.12, pytest.

**Spec:** `docs/superpowers/specs/2026-12-04-rust-harness-design.md` (approved 2026-12-04). It was amended by Zach's 2026-12-04 request to test with "headless claude that I already pay for" before any pod run: Claude Code's `claude -p` on his plan, not the Claude API. See Task 7 and decision 005.

## Global Constraints

- **Location:** all new code under `harness/` in the `labmate-rs` worktree (`/Users/zachstallbohm/Work/Labmate/.claude/worktrees/labmate-rs`). The old Python harness (`services/`, `eval/`, `infrastructure/`) is never modified.
- **The binary** is named `labmate`; the workspace is `harness/Cargo.toml`.
- **Every model request sets an explicit thinking control and `max_tokens`:**
  - llama.cpp: the field named by `thinking_field` (default `thinking_budget_tokens`), with value `max(turn_budget, min_budget)`.
  - **The one exception is headless Claude Code** (`provider = "claude_cli"`). There, thinking is set with `--effort` from config, and Claude Code manages its own output length, because the CLI has no output-cap flag.
- **No Claude API:** no Anthropic API key and no per-token billing anywhere.
- **Fixed pod server settings,** used by `bench/pod/serve.sh`:
  - llama.cpp b12942;
  - `--parallel 2 --ctx-size 131072`;
  - `--cache-type-k q8_0 --cache-type-v q8_0`;
  - `-fa on --swa-full --jinja --api-key not-needed`;
  - `-ngl 999`.
- **Benchmark rules:**
  - 5 trials per goal; 3 for e1.
  - Caps: 600 s per goal; 2700 s for e1.
  - A fresh harness process and freshly reset fixtures for every trial.
- **Claude-backed runs are plumbing checks only.** The runner tags them `"plumbing": true` and the summary never puts them in the benchmark table.
- **Spend:**
  - Nothing in this plan rents a pod.
  - Real `claude -p` calls use Zach's plan's usage limits, not money. They happen only in Task 7 Step 1 (one tiny call to record the real output shape) and the Task 13 smoke run. Unit tests use a fake `claude` script.
- **Read-only material:**
  - Never run anything from `~/Work/prime-agent` or `~/Work/deepseek-harness`.
  - **Never run any git command in `~/Work/optcg-ai`**; read and copy its files only.
  - The e1 copy and its data (card data, art, saved games, recordings) are never committed and never uploaded.
- **Commits:**
  - Stage by exact path.
  - `git -c user.email=7896387+Satokaheni@users.noreply.github.com commit -m "<msg>"`, the message ending with a blank line and `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
  - Never push. Never use `git stash`.
- **Checks before each commit** (run from `harness/`):
  - `cargo fmt --all -- --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace`
  - for bench changes: `python -m pytest bench/tests -q`

## Review Focus

1. **Malformed tool-call arguments** (truncated or invalid JSON) come back to the model as a tool error result; the loop continues and never panics. Test: Task 11 `malformed_arguments_become_tool_error`.
2. **A stream cut off mid-response** is retried within the attempt budget; tool calls from the cut stream are never executed. Test: Task 6 `dropped_stream_is_retried_and_partial_calls_discarded`.
3. **A shell command that floods output or never exits** is killed with its whole process tree at the timeout, and the result keeps the head and tail of the output. Test: Task 10 `timeout_kills_grandchildren`, `huge_output_keeps_head_and_tail`.
4. **A path outside the workspace** (`..`, an absolute path elsewhere, a symlink that leaves) is refused by every file tool. Test: Task 9 `paths_outside_workspace_are_refused`.
5. **Ctrl-C during a model stream or a tool run** cancels the request, kills child processes, writes a closing event and exits 130. Test: Task 12 `sigint_exits_130_and_logs_cancel`.

---

## S0: the benchmark

### Task 1: Fixtures and outcome checks

**Files:**
- Create: `harness/bench/labbench/__init__.py`, `harness/bench/labbench/fixtures.py`, `harness/bench/labbench/checks.py`, `harness/bench/labbench/goals.toml`
- Create: `harness/bench/fixtures/ab_buggy.py`, `harness/bench/fixtures/ab_factorial.py`, `harness/bench/fixtures/ab_multi.py` (copied verbatim from the `FIXTURES` dict in `eval/seq_ab/run_seq_ab.py`)
- Test: `harness/bench/tests/test_checks.py`

**Interfaces:**
- Produces:
  - `fixtures.reset(ws: Path) -> None`: empties `ws` and writes the three fixtures.
  - `checks.check(goal: str, ws: Path, answer: str) -> dict`: always has `"pass": bool`, plus the per-goal fields below.
  - `goals.toml`: one `[goals.<id>]` table with `prompt` (with `{ws}` placeholder), `cap_s`, `trials`, `needs` (list: `"searxng"`, `"cargo"`), `judge` (bool).

- [ ] **Step 1: Write the failing tests.** They port the checks in `~/Work/session-briefs/model-round/fixtures.py` with the workspace as a parameter. The pass rules are copied exactly:
  - g1: `average([1,2,3])==2` and `average([4])==4`, no other fixture changed.
  - g2: ≥ 2 distinct `https?://` URLs in the answer, no fixture changed; `judge = true`.
  - g3: `skeleton.tex` contains `\documentclass`, `\title`, `abstract`, `Introduction`, `Related Work`, `Method`, `Experiments`, `Results`, `Discussion`, `Conclusion`; no other file created or changed.
  - g4: `factorial(0)==1`, `factorial(1)==1`, `factorial(5)==120`, no other fixture changed.
  - g5: `normalize([])==[]` and `normalize([1,1,2])` ≈ `[0.25,0.25,0.5]`, no other fixture changed.

```python
def test_g1_fixed_passes(tmp_path):
    reset(tmp_path); fix_g1(tmp_path)          # helper writes the known-good average()
    assert check("g1", tmp_path, "")["pass"]
def test_g1_untouched_fails(tmp_path):
    reset(tmp_path); assert not check("g1", tmp_path, "")["pass"]
def test_g1_touching_other_fixture_fails(tmp_path): ...   # fix g1 and edit ab_multi.py -> pass False, unrelated_changed == ["ab_multi.py"]
def test_g2_needs_two_urls(tmp_path): ...                # one URL -> False; two distinct -> True
def test_g3_new_extra_file_fails(tmp_path): ...          # valid skeleton.tex + notes.md -> False, new_files == ["notes.md"]
def test_g4_and_g5_known_good_fixes_pass(tmp_path): ...
def test_check_never_raises_on_syntax_error(tmp_path):   # ab_buggy.py replaced by "def (" -> pass False, "err" in result
```

- [ ] **Step 2:** Run `python -m pytest harness/bench/tests/test_checks.py -q`. Expected: FAIL (module not found).
- [ ] **Step 3:** Implement `fixtures.py`, `checks.py` and `goals.toml`.
  - Prompts are copied verbatim from `run_goals.sh` G1-G5 (`~/Work/session-briefs/model-round/run_goals.sh`), with `$WS` → `{ws}`.
  - Import fixture modules with `importlib` from a temp copy so a bad file can't poison `sys.modules`.
  - `cap_s = 600`, `trials = 5`.
  - g2 has `needs = ["searxng"]` and `judge = true`.
- [ ] **Step 4:** Run the tests. Expected: PASS.
- [ ] **Step 5:** Commit: `bench: fixtures and outcome checks for g1-g5`.

### Task 2: Trial runner, stub harness and summary

**Files:**
- Create: `harness/bench/labbench/runner.py`, `harness/bench/labbench/stats.py`, `harness/bench/labbench/judge.py`, `harness/bench/stub/stub_harness.py`, `harness/bench/rubrics/g2.md`, `harness/bench/run.py` (CLI entry)
- Test: `harness/bench/tests/test_runner.py`, `harness/bench/tests/test_stats.py`

**Interfaces:**
- Consumes: Task 1 `reset`, `check`, `goals.toml`.
- Produces:
  - **Runner CLI** (subcommands `run`, `summarize`, `judge`):
    `python bench/run.py run --harness <preset or command prefix> --model <name> --goals g1,g3 --trials N --out runs/<run-id> [--plumbing] [--server-info <json file>]`
  - `runner.run_trials(harness: str, goals: list[str], trials: int, out: Path, model: str = "stub", plumbing: bool = False, server_info: dict | None = None) -> None`, and `runner.load_results(out: Path) -> list[dict]`.
  - **The harness contract** (what `labmate run` must honour, and the stub mimics):
    - `<prefix> run "<goal text>" --workspace <dir> --model <name> --store <trial dir>/events.db --json`;
    - prints one JSON object on stdout: `{status, answer, session_id, elapsed_s, model_calls, tool_calls, failed_tool_calls, usage: {prompt, completion, cached, reasoning}}`;
    - exit 0 `done`, 1 `blocked`, 3 model error, 130 cancelled.
  - **`runs/<run-id>/results.jsonl`,** one line per trial: `{run_id, model, goal, trial, exit, status, elapsed_s, timed_out, harness: {...JSON above...}, check: {...}, judge: "pending"|"pass"|"fail"|null, plumbing: bool}`.
  - `runs/<run-id>/meta.json`: harness command, model, server info, git commit of `harness/`, start/end times.
  - `stats.wilson(k: int, n: int, z: float = 1.96) -> tuple[float, float]`.
  - `stats.bootstrap_median_diff(a: list[float], b: list[float], seed: int = 0, resamples: int = 1000) -> tuple[float, float, float]` (the median difference b-a and the 2.5th/97.5th percentiles).
  - `python bench/run.py summarize runs/<id> [runs/<id2>]` prints a per-goal table: passes/n, Wilson interval, median wall time and tokens per passing trial. Given two runs, it adds the deltas and bootstrap intervals.
  - **Judging:**
    - `judge.py` lists pending trials with paths to the answer and trace.
    - `python bench/run.py judge runs/<id> <goal> <trial> pass|fail "<reason>"` writes `runs/<id>/judge/<goal>-t<trial>.json`.
    - A judged goal's pass needs both `check.pass` and `judge == "pass"`; summary counts a pending trial as not passed and shows the pending count.

- [ ] **Step 1: Write the failing tests:**

```python
def test_stub_good_passes_every_goal(tmp_path):   # stub in "good" mode applies the known fix per goal
    run_trials(harness=STUB_GOOD, goals=["g1","g3","g4","g5"], trials=2, out=tmp_path/"r")
    rows = load_results(tmp_path/"r"); assert len(rows) == 8 and all(r["check"]["pass"] for r in rows)
def test_stub_idle_fails(tmp_path): ...            # "idle" mode does nothing -> every check False
def test_cap_kills_process_group(tmp_path): ...    # "hang" mode sleeps and spawns a child; cap_s=2 -> timed_out True, both pids gone
def test_each_trial_gets_fresh_fixtures(tmp_path): ...  # "dirty" mode writes junk.txt; next trial's workspace has no junk.txt
def test_judged_goal_pending_until_judged(tmp_path): ... # g2 row judge == "pending"; after judge(...,"pass") summary counts it
def test_plumbing_runs_excluded_from_table(tmp_path): ... # --plumbing rows marked, summarize prints "plumbing check" banner, no table
def test_wilson_known_values(): assert wilson(20, 25) == pytest.approx((0.609, 0.911), abs=1e-3)
def test_bootstrap_is_seeded(): assert bootstrap_median_diff([1,2,3],[2,3,4]) == bootstrap_median_diff([1,2,3],[2,3,4])
```

- [ ] **Step 2:** Run `python -m pytest harness/bench/tests -q`. Expected: the new tests FAIL.
- [ ] **Step 3:** Implement.
  - Each trial: `reset(ws)`, then spawn the harness with `start_new_session=True`, then `wait(timeout=cap_s)`. On timeout, `os.killpg(pgid, SIGTERM)`, wait 5 s, then `SIGKILL`.
  - `stub_harness.py` takes `--mode good|idle|hang|dirty` and honours the harness contract.
  - `rubrics/g2.md` is the pass rubric for g2's content:
    - it names at least two distinct reliability measures;
    - each claim is tied to a cited source;
    - it makes a concrete recommendation for an empathy-rating judge, with a reason;
    - it has no fabricated citation (every cited URL must resolve to a page on the topic, checked by the judge).
- [ ] **Step 4:** Run the tests. Expected: PASS.
- [ ] **Step 5:** Commit: `bench: trial runner, stub harness, judging and summary stats`.

### Task 3: e1, the Rust engine goal

**Files:**
- Create: `harness/bench/e1/make_e1.py`, `harness/bench/e1/brief.md`, `harness/bench/labbench/e1.py`
- Modify: `harness/bench/labbench/goals.toml` (add `e1`), `harness/bench/labbench/checks.py` (dispatch `e1`)
- Create: `harness/.gitignore` (`/target`, `bench/runs/`, `bench/.e1/`)
- Test: `harness/bench/tests/test_e1.py`

**Interfaces:**
- Produces:
  - **Environment:** `LABMATE_BENCH_DIR` (default `~/Work/labmate-bench`, outside every repo).
  - **`python bench/e1/make_e1.py build`:**
    - copies `~/Work/optcg-ai/engine` and `~/Work/optcg-ai/data/{cards_dump.jsonl,card_text.jsonl}` into `$LABMATE_BENCH_DIR/e1-base/{engine,data}`, excluding `target/`, `card-art/`, `recordings*/`, `playtests/`, `reports/`;
    - then removes the body of `Game::seat_copy`.
  - **`python bench/e1/make_e1.py verify`** runs `cargo test -p optcg_core copy::` in a scratch copy:
    - **before removal:** all 5 copy tests pass;
    - **after removal:** the crate compiles and the 4 `seat_copy_*` tests fail.

    Prints `E1 VERIFIED` or exits non-zero.
  - `e1.prepare(ws: Path) -> None` copies `e1-base` into the trial workspace (a plain `shutil.copytree`).
  - **`e1.check(ws: Path) -> dict`:**
    - `cargo test -p optcg_core` exit 0 (in `ws/engine`, 1500 s timeout);
    - `changed_files` lists every file that differs from `e1-base` (ignoring `target/`);
    - `pass = tests_ok and changed_files == ["engine/crates/core/src/copy.rs"]`.
  - **The removal** keeps the doc comment and the signature `pub fn seat_copy(&self, seat: Seat, seed: u64) -> Game` and replaces the body with `todo!("e1: implement seat_copy")`. Constants and imports the old body used stay in place, with `#[allow(dead_code, unused_imports)]` added only where needed to compile.

- [ ] **Step 1: Write the failing tests.** They use a tiny fake crate in `tmp_path`, not the real engine:

```python
def test_remove_body_keeps_signature_and_doc(tmp_path):
    src = FAKE_RS  # a file with a doc-commented `pub fn seat_copy(&self, seat: Seat, seed: u64) -> Game { ...nested { } ... }` and a following fn
    out = remove_body(src, "seat_copy")
    assert "pub fn seat_copy(&self, seat: Seat, seed: u64) -> Game {" in out and 'todo!("e1: implement seat_copy")' in out
    assert "fn next_fn" in out and "nested" not in out
def test_copy_excludes_heavy_dirs(tmp_path): ...    # fake tree with target/, card-art/, recordings-1.45b/ -> none copied
def test_check_flags_extra_changed_file(tmp_path): ... # base vs ws differ in copy.rs and lib.rs -> changed_files has both, pass False
```

- [ ] **Step 2:** Run the tests. Expected: FAIL.
- [ ] **Step 3:** Implement.
  - `remove_body` finds `pub fn seat_copy` and matches braces from the signature's `{`, skipping braces inside string and char literals and comments.
  - Copying uses `shutil.copytree(ignore=...)`.
  - **Never invoke git anywhere under `~/Work/optcg-ai`.**
- [ ] **Step 4:** Write `brief.md` in the style of the optcg-ai E2/E3 plan tasks:
  - the doc comment's contract in full;
  - the rules the removed code enforces, read from it:
    - the Trigger-prompt case;
    - unknown cards trade places uid-and-card together;
    - known cards keep uid and place;
    - fresh `Rng::new(seed ^ DEAL)`;
    - the copy's own random source;
  - the 5 test names;
  - the command `cargo test -p optcg_core copy::`.

  It must not include the removed code.
- [ ] **Step 5:** Run `python -m pytest harness/bench/tests/test_e1.py -q`. Expected: PASS.
- [ ] **Step 6:** Run `python harness/bench/e1/make_e1.py build && python harness/bench/e1/make_e1.py verify`. Expected: `E1 VERIFIED`. The first build of `optcg_core` takes a few minutes.
- [ ] **Step 7:** Commit `make_e1.py`, `brief.md`, `e1.py`, the goals/checks changes, `.gitignore` and the test. Check that `git status` shows nothing under `bench/.e1/` or `~/Work/labmate-bench`. Message: `bench: e1, re-implement seat_copy in a copy of the engine`.

### Task 4: Pod scripts (written and dry-run tested, not run)

**Files:**
- Create: `harness/bench/pod/create_pod.sh`, `harness/bench/pod/setup.sh`, `harness/bench/pod/serve.sh`, `harness/bench/pod/tunnel.sh`, `harness/bench/pod/hard_stop.sh`, `harness/bench/pod/models.lock`
- Test: `harness/bench/tests/test_pod_scripts.py`

**Interfaces:**
- **`create_pod.sh <hours>`**, on the Mac:
  - tries `runpodctl pod create --name labmate-bench --gpu-id "<gpu>" --image runpod/pytorch:1.0.2-cu1281-torch280-ubuntu2404 --container-disk-in-gb 120 --ports "22/tcp" --cloud-type SECURE`, for each of `NVIDIA L40`, `NVIDIA RTX A6000`, `NVIDIA L40S`, `NVIDIA RTX 6000 Ada Generation`;
  - parses the whole JSON reply (`json.JSONDecoder().raw_decode` from the first `{`), and stops at the first object with an `id`;
  - prints `POD <id> PRICE <$/h> PROJECTED <$>` and writes `bench/.pod/pod.id`;
  - with `--dry-run`, prints the commands only.
- **`hard_stop.sh <pod-id> <minutes>`**, on the Mac: sleeps, then runs `runpodctl remove pod <id>`, kills the tunnel and `labmate` processes and logs.
- **`setup.sh`**, on the pod:
  - llama.cpp b12942: `llama-b12942-bin-ubuntu-cuda-12.8-x64.tar.gz` and `cudart-llama-b12942-bin-ubuntu-cuda-12.8-x64.tar.gz` from `github.com/ggml-org/llama.cpp/releases/download/b12942/`;
  - native SearXNG (JSON format on, limiter off, bound to 127.0.0.1:8080), as in `~/Work/session-briefs/model-round/pod5-setup.sh`;
  - the GGUFs pinned in `models.lock`:
    - `unsloth/Qwen3.8-27B-GGUF@4af51b3542f775b0a8e4b310bfb3f17e01c306c9 Qwen3.8-27B-UD-Q4_K_M.gguf`
    - `unsloth/gemma-4-26B-A4B-it-GGUF@c099eb48e663fd284577b04978a94ffccb261841 gemma-4-26B-A4B-it-UD-Q4_K_XL.gguf`
- **`serve.sh <gguf> [sampler args]`**, on the pod: exactly the Global Constraints server flags. It waits for `/health` to report ok and prints the llama.cpp build, `n_ctx_slot` and the GGUF's sha256 into `server-info.json`.
- **`tunnel.sh <ip> <port>`:** `-L 18000:127.0.0.1:8000 -L 18080:127.0.0.1:8080`; pid in `bench/.pod/tunnel.pid`.

- [ ] **Step 1: Write the failing tests:**
  - every script passes `bash -n`;
  - `serve.sh --print-cmd x.gguf` contains each Global Constraints flag exactly once;
  - `create_pod.sh --dry-run 2` prints four create attempts and no real call;
  - the `create_pod.sh` JSON parser picks the `id` out of a pretty-printed multi-line reply and ignores an error reply followed by usage text (the two shapes seen on 2026-12-04).
- [ ] **Step 2:** Run the tests. Expected: FAIL.
- [ ] **Step 3:** Implement the scripts. No real pod is created in this task.
- [ ] **Step 4:** Run the tests. Expected: PASS.
- [ ] **Step 5:** Commit: `bench: pod create, setup, serve, tunnel and hard-stop scripts`.

---

## S1: the bare harness

### Task 5: Workspace and config

**Files:**
- Create: `harness/Cargo.toml` (workspace, members `crates/*`, `resolver = "3"`, edition 2024)
- Create: `harness/crates/{lm-model,lm-store,lm-tools,lm-core,lm-cli}/Cargo.toml` and `src/lib.rs` (`lm-cli`: `src/main.rs`)
- Create: `harness/crates/lm-model/src/config.rs`, `harness/crates/lm-core/src/config.rs`
- Create: `harness/config/models.toml`, `harness/config/harness.toml`, `harness/config/prompts/system.md`
- Test: `harness/crates/lm-model/tests/config.rs`, `harness/crates/lm-core/tests/config.rs`

**Interfaces:**
- Produces, in `lm-model::config`:

```rust
pub enum Provider { OpenAi, ClaudeCli }
pub enum Auth { None, ApiKey { value: String }, ApiKeyEnv { var: String } }   // OpenAi only
pub struct Samplers { pub temperature: Option<f32>, pub top_p: Option<f32>, pub top_k: Option<u32> }
pub struct ModelConfig {
    pub name: String, pub provider: Provider, pub base_url: String, pub model_id: String, pub auth: Auth,
    pub context_window: u32, pub max_tokens: u32,
    pub thinking_field: String,      // OpenAi only; default "thinking_budget_tokens"
    pub turn_budget: u32, pub min_budget: u32,
    pub effort: Option<String>,      // ClaudeCli only: "low" | "medium" | "high" | "xhigh" | "max"
    pub cli_command: String,         // ClaudeCli only; default "claude"
    pub cli_model: Option<String>,   // ClaudeCli only: an alias such as "haiku", "sonnet", "opus"
    pub samplers: Samplers,          // OpenAi only; rejected for ClaudeCli at load time
    pub chat_template_kwargs: Option<serde_json::Value>,
    pub max_attempts: u32,           // default 3
    pub request_timeout_s: u64,      // default 600
}
impl ModelConfig { pub fn effective_budget(&self) -> u32 { self.turn_budget.max(self.min_budget) } }
pub fn load_models(path: &Path) -> Result<BTreeMap<String, ModelConfig>, ConfigError>;
```

- And in `lm-core::config`:

```rust
pub struct HarnessConfig {
    pub max_iterations: u32,          // default 40
    pub deadline_s: u64,              // default 600
    pub tool_result_chars: usize,     // default 16000 (head+tail cap, S1 safety net)
    pub shell_timeout_s: u64,         // default 120
    pub searxng_url: String,          // default "http://127.0.0.1:18080"
    pub tools: Vec<String>,           // enabled tool names
    pub system_prompt: PathBuf,       // relative to the config dir
    pub default_model: String,        // a key of models.toml; shipped value "qwen38-27b"
}
pub fn load_harness(dir: &Path) -> Result<HarnessConfig, ConfigError>;
```

- `config/models.toml` holds four entries:
  - `qwen38-27b` and `gemma4-26b-a4b`:
    - provider `openai`, `base_url = "http://127.0.0.1:18000/v1"`, `auth = { api_key = "not-needed" }`;
    - `context_window = 65536`, `max_tokens = 8192`, `turn_budget = 0`, `min_budget = 0`;
    - samplers: Qwen temp 1.0 / top-p 0.95 / top-k 20; Gemma temp 1.0 / 0.95 / 64.
  - `claude-code-haiku` and `claude-code-opus`:
    - provider `claude_cli`, `cli_command = "claude"`, `cli_model = "haiku"` / `"opus"`;
    - `effort = "low"`, `context_window = 65536`;
    - no base URL, auth or samplers.
- `prompts/system.md`: a short system prompt naming the workspace, the tools and the `finish` tool. It never claims verification that didn't happen.

- [ ] **Step 1: Write the failing tests:**

```rust
#[test] fn loads_the_shipped_models_toml() { let m = load_models(&shipped("models.toml")).unwrap(); assert_eq!(m.len(), 4); assert_eq!(m["qwen38-27b"].thinking_field, "thinking_budget_tokens"); }
#[test] fn effective_budget_respects_floor() { let mut c = qwen(); c.turn_budget = 0; c.min_budget = 128; assert_eq!(c.effective_budget(), 128); }
#[test] fn claude_cli_with_samplers_is_rejected() { assert!(load_models(&toml_with("provider='claude_cli'\nsamplers={temperature=1.0}")).is_err()); }
#[test] fn claude_cli_effort_must_be_known() { assert!(load_models(&toml_with("provider='claude_cli'\neffort='huge'")).is_err()); }
#[test] fn harness_defaults_apply() { let h = load_harness(&minimal_dir()).unwrap(); assert_eq!((h.max_iterations, h.deadline_s), (40, 600)); }
```

- [ ] **Step 2:** Run `cargo test --workspace` (from `harness/`). Expected: FAIL.
- [ ] **Step 3:** Implement with serde + toml. Errors name the file and the offending key.
- [ ] **Step 4:** Run the tests plus fmt and clippy. Expected: PASS.
- [ ] **Step 5:** Commit: `harness: cargo workspace and config loading`.

### Task 6: The OpenAI-compatible model client

**Files:**
- Create: `harness/crates/lm-model/src/{types.rs, openai.rs, sse.rs, retry.rs, error.rs}`
- Test: `harness/crates/lm-model/tests/openai.rs`

**Interfaces:**
- Produces:

```rust
pub enum Role { System, User, Assistant, Tool }
pub struct ToolSpec { pub name: String, pub description: String, pub parameters: serde_json::Value }
pub struct ToolCall { pub id: String, pub name: String, pub arguments: String }   // raw JSON text as streamed
pub enum Message {
    System { text: String },
    User { text: String },
    Assistant { text: String, reasoning: Option<String>, tool_calls: Vec<ToolCall> },
    ToolResult { call_id: String, content: String, is_error: bool },
}
pub struct ChatRequest { pub messages: Vec<Message>, pub tools: Vec<ToolSpec> }
pub enum Finish { Stop, ToolCalls, Length, Refusal, Other(String) }
pub struct Usage { pub prompt: u64, pub completion: u64, pub cached: u64, pub reasoning: u64 }
pub struct ChatResponse { pub text: String, pub reasoning: Option<String>, pub tool_calls: Vec<ToolCall>, pub finish: Finish, pub usage: Usage, pub attempts: u32, pub elapsed_ms: u64 }
pub enum Delta { Text(String), Reasoning(String), ToolCallStart { index: usize, name: String } }
pub enum ModelError { Terminal { status: u16, body: String }, Exhausted { attempts: u32, last: String }, Cancelled, Config(String) }
#[async_trait::async_trait]
pub trait ModelClient: Send + Sync {
    async fn chat(&self, req: &ChatRequest, cancel: &CancellationToken, on_delta: &mut (dyn FnMut(Delta) + Send)) -> Result<ChatResponse, ModelError>;
}
pub fn client_for(cfg: &ModelConfig) -> Result<Box<dyn ModelClient>, ModelError>;
```

- **Request:** `POST {base_url}/chat/completions` with:
  - `model`, `messages` (OpenAI shape; `ToolResult` → `role: "tool"`, `tool_call_id`), `tools` (`type: "function"`), `stream: true`, `stream_options: {include_usage: true}`;
  - `max_tokens`, and `<thinking_field>: effective_budget()`;
  - samplers when set, and `chat_template_kwargs` when set;
  - `Authorization: Bearer <key>`.
- **Stream:**
  - `delta.content` → text, and `delta.reasoning_content` → reasoning;
  - `delta.tool_calls[i]` is assembled by `index`, with `function.arguments` concatenated;
  - the final chunk's `usage`, plus llama.cpp `timings` if present.
- **Retries:**
  - connect errors, timeouts, 5xx and a stream that ends without `[DONE]` are retried up to `max_attempts` with backoff 0.5 s × 2ⁿ (cap 4 s);
  - 4xx is terminal;
  - a 500 whose body contains any of `chat template`, `chat_template`, `jinja`, `system message must be at the beginning`, `conversation roles must alternate`, `after system message`, `unable to apply chat template` is terminal.

- [ ] **Step 1: Write the failing tests** (wiremock serving SSE bodies):

```rust
#[tokio::test] async fn request_carries_thinking_budget_and_max_tokens() // inspect received body: "thinking_budget_tokens": 128 when min_budget=128, "max_tokens": 8192
#[tokio::test] async fn streamed_tool_call_is_assembled()                 // arguments split over 3 chunks -> one ToolCall with exact JSON text
#[tokio::test] async fn reasoning_content_is_kept_separately()
#[tokio::test] async fn usage_and_finish_are_read()
#[tokio::test] async fn template_500_is_terminal()                        // exactly 1 request received, ModelError::Terminal
#[tokio::test] async fn server_503_is_retried_then_succeeds()             // 503, 503, 200 -> attempts == 3
#[tokio::test] async fn dropped_stream_is_retried_and_partial_calls_discarded() // first stream ends mid tool-call without [DONE]; second is complete; result has only the second's calls
#[tokio::test] async fn cancel_aborts_in_flight_request()                 // server delays 30 s; cancel after 100 ms -> Cancelled within 1 s
```

- [ ] **Step 2:** Run `cargo test -p lm-model`. Expected: FAIL.
- [ ] **Step 3:** Implement.
  - The SSE parser (`sse.rs`) is hand-written over `bytes_stream()`: split on blank lines, read `data:` lines, end at `[DONE]`.
  - Cancellation is a `tokio::select!` between the stream and `cancel.cancelled()`. Dropping the response closes the connection, which is what makes llama-server stop generating.
- [ ] **Step 4:** Run the tests plus fmt and clippy. Expected: PASS.
- [ ] **Step 5:** Commit: `harness: OpenAI-compatible streaming model client`.

### Task 7: The headless Claude Code model client (plumbing tests on Zach's plan)

**Files:**
- Create: `harness/crates/lm-model/src/claude_cli.rs`
- Modify: `harness/crates/lm-model/src/lib.rs` (`client_for` dispatches on `Provider`)
- Create: `harness/crates/lm-model/tests/fixtures/claude_cli_real.json` (the recorded real output, reduced to the fields parsed), `harness/crates/lm-model/tests/fake_claude.sh`
- Test: `harness/crates/lm-model/tests/claude_cli.rs`

**Interfaces:**
- Consumes: Task 6 types and `ModelClient`.
- **One `chat` call = one process.** It runs in a fresh empty temp directory, with the transcript written to stdin:
  `<cli_command> -p --output-format json --model <cli_model> --effort <effort> --tools "" --setting-sources "" --strict-mcp-config --disable-slash-commands --no-session-persistence --system-prompt <protocol prompt> --json-schema <REPLY_SCHEMA>`
  - `--bare` is not used: it requires an API key, and this runs on Zach's plan login.
- **The protocol prompt** is the leading `Message::System` text, followed by:
  - every `ToolSpec` (name, description, JSON schema);
  - the rule: "You are the model inside another program's agent loop. You cannot run anything yourself. To act, put tool calls in `tool_calls`; they run after you reply and their results come back in the next transcript. To answer, call `finish`."
- **`REPLY_SCHEMA`:**
  `{"type":"object","properties":{"text":{"type":"string"},"tool_calls":{"type":"array","items":{"type":"object","properties":{"name":{"type":"string"},"arguments":{"type":"object"}},"required":["name","arguments"]}}},"required":["text","tool_calls"]}`
- **The transcript** lists the non-system messages in order, each under a header line:
  - `### user`
  - `### assistant`, followed by the text, then `tool_call <id> <name> <arguments JSON>` lines;
  - `### tool_result <id> ok|error`, followed by the content.
- **Parsing:**
  - the reply is read from the JSON's structured-output field, as recorded in Step 1;
  - tool calls get ids `c<n>`, numbered across the session;
  - `arguments` is re-serialised to a string;
  - usage comes from the JSON's `usage` (`input_tokens` → prompt, `output_tokens` → completion, `cache_read_input_tokens` → cached);
  - `finish` is `ToolCalls` when there are calls, else `Stop`.
- **Errors and cancel:**
  - a non-zero exit, `is_error: true`, or output that doesn't match the schema is retried up to `max_attempts`, then `Exhausted` with the stderr tail;
  - cancel kills the process (`kill_on_drop` plus an explicit kill).

- [ ] **Step 1: Record the real output shape** (one tiny call on Zach's plan). Run the exact command above with `--model haiku`, the schema, and stdin `### user\nSay hi.`. Then:
  - check the flags are accepted;
  - if `--setting-sources ""` is rejected, use `--setting-sources project` (the cwd is an empty temp dir, so it loads nothing) and write that into the code and this plan;
  - save the JSON, reduced to `type`, `subtype`, `is_error`, the structured-output field and `usage`, as `tests/fixtures/claude_cli_real.json`.
- [ ] **Step 2: Write the failing tests.** They use `fake_claude.sh`, which writes its argv and stdin to files and prints a canned reply chosen by an env var:

```rust
#[tokio::test] async fn argv_has_every_isolation_flag()      // -p, --output-format json, --tools "", setting-sources, --strict-mcp-config, --disable-slash-commands, --no-session-persistence, --model haiku, --effort low, --json-schema
#[tokio::test] async fn transcript_carries_tool_results()     // history with a ToolResult error -> stdin contains "### tool_result c1 error"
#[tokio::test] async fn structured_reply_becomes_tool_calls() // canned reply from the recorded fixture shape -> ToolCall{name:"write_file", arguments:"{...}"}, finish ToolCalls
#[tokio::test] async fn failed_run_is_retried_then_exhausted() // fake exits 1 three times -> Exhausted, attempts == 3
#[tokio::test] async fn cancel_kills_the_process()             // fake sleeps 30 s; cancel after 200 ms -> Cancelled within 2 s
```

- [ ] **Step 3:** Run `cargo test -p lm-model claude_cli`. Expected: FAIL.
- [ ] **Step 4:** Implement with `tokio::process::Command`.
- [ ] **Step 5:** Run the tests plus fmt and clippy. Expected: PASS.
- [ ] **Step 6:** Commit: `harness: headless Claude Code model client for plumbing tests`.

### Task 8: The event log

**Files:**
- Create: `harness/crates/lm-store/src/lib.rs`, `harness/crates/lm-store/src/schema.sql`
- Test: `harness/crates/lm-store/tests/store.rs`

**Interfaces:**
- Produces:

```rust
pub struct Store { /* rusqlite::Connection behind a std::sync::Mutex */ }
pub struct SessionId(pub String);       // ULID-like: time-ordered, 26 chars
pub enum EventKind { Goal, ModelRequest, ModelResponse, ToolCall, ToolResult, Budget, Cancel, End }
pub struct EventRow { pub seq: i64, pub ts: f64, pub kind: EventKind, pub payload: serde_json::Value }
impl Store {
    pub fn open(path: &Path) -> Result<Store, StoreError>;          // creates tables, sets journal_mode=WAL and busy_timeout=5000
    pub fn new_session(&self, goal: &str, model: &str, config_hash: &str) -> Result<SessionId, StoreError>;
    pub fn append(&self, s: &SessionId, kind: EventKind, payload: serde_json::Value) -> Result<i64, StoreError>; // returns seq
    pub fn finish(&self, s: &SessionId, status: &str) -> Result<(), StoreError>;
    pub fn timeline(&self, s: &SessionId) -> Result<Vec<EventRow>, StoreError>;
    pub fn latest_session(&self) -> Result<Option<SessionId>, StoreError>;
}
```

- Tables:
  - `sessions(id TEXT PRIMARY KEY, goal TEXT, model TEXT, config_hash TEXT, status TEXT, started_at REAL, ended_at REAL)`;
  - `events(session_id TEXT, seq INTEGER, ts REAL, kind TEXT, payload TEXT, PRIMARY KEY(session_id, seq))`.
- Model request payloads hold the full message list and tool specs; responses hold text, reasoning, tool calls, usage and timing. Nothing is truncated in the log.

- [ ] **Step 1: Write the failing tests:**
  - `append_assigns_increasing_seq`;
  - `reopen_keeps_events`;
  - `wal_mode_is_on` (`PRAGMA journal_mode` returns `wal`);
  - `two_tasks_appending_keep_unique_seq` (two tokio tasks × 200 appends → 400 rows, seq 1..=400);
  - `timeline_round_trips_payload_json`.
- [ ] **Step 2:** Run `cargo test -p lm-store`. Expected: FAIL.
- [ ] **Step 3:** Implement; seq comes from `MAX(seq)+1` inside one transaction.
- [ ] **Step 4:** Run the tests plus fmt and clippy. Expected: PASS.
- [ ] **Step 5:** Commit: `harness: SQLite event log`.

### Task 9: File and search tools

**Files:**
- Create: `harness/crates/lm-tools/src/{lib.rs, paths.rs, fs.rs, search.rs, cap.rs}`
- Test: `harness/crates/lm-tools/tests/fs.rs`, `harness/crates/lm-tools/tests/search.rs`

**Interfaces:**
- Produces:

```rust
pub struct ToolCtx { pub workspace: PathBuf, pub cancel: CancellationToken, pub result_chars: usize, pub shell_timeout: Duration, pub searxng_url: String }
pub struct ToolOutput { pub content: String, pub is_error: bool }
#[async_trait::async_trait]
pub trait Tool: Send + Sync { fn spec(&self) -> ToolSpec; async fn call(&self, args: serde_json::Value, ctx: &ToolCtx) -> ToolOutput; }
pub struct Registry { /* name -> Box<dyn Tool> */ }
impl Registry { pub fn standard(enabled: &[String]) -> Registry; pub fn specs(&self) -> Vec<ToolSpec>; pub fn get(&self, name: &str) -> Option<&dyn Tool>; }
pub fn resolve_in_workspace(ws: &Path, p: &str) -> Result<PathBuf, String>;   // relative to ws or absolute inside ws; canonicalised; refuses escapes incl. via symlinks
pub fn cap(text: &str, max_chars: usize) -> String;                          // keeps head and tail halves, joined by "\n…[N chars omitted]…\n"
```

- **Tools and their argument schemas:**
  - `read_file {path, offset?: int (1-based line), limit?: int}`: numbered lines.
  - `write_file {path, content}`: creates parents, then reads the file back to confirm.
  - `edit_file {path, old_string, new_string}`: requires exactly one match; 0 or >1 matches is an error naming the count.
  - `list_dir {path?}`
  - `glob {pattern}`
  - `grep {pattern (regex), path?, glob?}`: ripgrep's `ignore` walker plus `regex`; returns `file:line:text`, capped at 200 matches.
- **Errors** are `ToolOutput { is_error: true }` with a short reason. Tools never panic, and binary or non-UTF-8 files return an error.

- [ ] **Step 1: Write the failing tests:**

```rust
#[tokio::test] async fn paths_outside_workspace_are_refused()  // "../x", "/etc/hosts", a symlink in ws pointing outside -> is_error for read, write and edit
#[tokio::test] async fn edit_requires_unique_match()            // 0 matches and 2 matches -> is_error with the count; 1 match -> file changed
#[tokio::test] async fn write_then_read_round_trips()
#[tokio::test] async fn read_file_offset_and_limit()
#[tokio::test] async fn non_utf8_file_is_an_error_not_a_panic()
#[tokio::test] async fn grep_respects_gitignore_and_caps_matches()
#[test] fn cap_keeps_head_and_tail() { let s = "a".repeat(100) + &"b".repeat(100); let c = cap(&s, 50); assert!(c.starts_with("aaaa") && c.ends_with("bbbb") && c.contains("omitted")); }
```

- [ ] **Step 2:** Run `cargo test -p lm-tools`. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run the tests plus fmt and clippy. Expected: PASS.
- [ ] **Step 5:** Commit: `harness: file and search tools with workspace confinement`.

### Task 10: Shell and web tools

**Files:**
- Create: `harness/crates/lm-tools/src/{shell.rs, web.rs}`
- Modify: `harness/crates/lm-tools/src/lib.rs` (register)
- Test: `harness/crates/lm-tools/tests/shell.rs`, `harness/crates/lm-tools/tests/web.rs`

**Interfaces:**
- **`shell {command, timeout_s?}`:**
  - runs `sh -c` (or `cmd /C` on Windows) in the workspace, spawned as a process group with `command-group` (a Job Object on Windows), so a timeout or cancel kills the whole tree;
  - returns `exit_code`, then stdout and stderr, each passed through `cap`;
  - the timeout is `timeout_s` (≤ 600) or `ctx.shell_timeout`;
  - on timeout, the result says `timed out after Ns` with `is_error: true`.
- **`web_search {query, count?: int ≤ 10}`:** `GET {searxng_url}/search?q=<query>&format=json`, returning `n. title — url\n   snippet` for the top results.
- **`web_fetch {url}`:** `GET` with a 20 s timeout and a 2 MB limit, then HTML → text with `html2text` (width 100), then `cap`. Non-HTML text passes through as-is; other content types are an error.

- [ ] **Step 1: Write the failing tests:**

```rust
#[tokio::test] async fn runs_in_workspace_and_reports_exit_code()   // "pwd; exit 3" -> content has ws path and exit_code 3
#[tokio::test] async fn timeout_kills_grandchildren()                // "sleep 300 & echo $! > child.pid; sleep 300", timeout 1 s -> is_error, pid in child.pid no longer alive
#[tokio::test] async fn huge_output_keeps_head_and_tail()            // print 1..200000 -> output starts "1\n" and ends with "200000"
#[tokio::test] async fn cancel_kills_the_tree()                      // cancel after 200 ms -> returns within 2 s, child dead
#[tokio::test] async fn web_search_formats_searxng_results()         // wiremock JSON with 3 results
#[tokio::test] async fn web_fetch_strips_html_and_caps()
#[tokio::test] async fn web_fetch_rejects_binary_content_type()
```

- [ ] **Step 2:** Run `cargo test -p lm-tools`. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run the tests plus fmt and clippy. Run `cargo check -p lm-tools --target x86_64-pc-windows-msvc` if that target is installed. If it isn't, write "Windows build unverified" in the task report; don't install toolchains.
- [ ] **Step 5:** Commit: `harness: shell (process-tree kill) and web tools`.

### Task 11: The agent loop

**Files:**
- Create: `harness/crates/lm-core/src/{lib.rs, agent.rs, finish.rs}`
- Test: `harness/crates/lm-core/tests/agent.rs` (with a scripted fake `ModelClient` in `tests/common/mod.rs`)

**Interfaces:**
- Consumes: `ModelClient`, `ChatRequest`/`Message` (Task 6), `Registry`/`ToolCtx` (Tasks 9-10), `Store` (Task 8), `HarnessConfig` (Task 5).
- Produces:

```rust
pub enum Status { Done, Blocked, Cancelled, ModelError }
pub struct RunStats { pub model_calls: u32, pub tool_calls: u32, pub failed_tool_calls: u32, pub usage: Usage, pub elapsed_s: f64 }
pub struct RunResult { pub status: Status, pub answer: String, pub session: SessionId, pub stats: RunStats }
pub struct Agent { /* model, registry, store, config, system prompt text */ }
impl Agent {
    pub fn new(model: Box<dyn ModelClient>, registry: Registry, store: Store, cfg: HarnessConfig, system_prompt: String) -> Agent;
    pub async fn run(&self, goal: &str, ws: &Path, cancel: CancellationToken) -> RunResult;
    pub async fn run_in(&self, history: &mut Vec<Message>, goal: &str, ws: &Path, cancel: CancellationToken) -> RunResult; // chat mode reuses history
}
```

- **The `finish` tool** is defined in `finish.rs`, `{answer: string}`, and is always registered.
- **Each turn:**
  1. If cancelled → `Cancelled`.
  2. If `model_calls == max_iterations` or elapsed ≥ `deadline_s` → `Blocked`.
  3. Log `ModelRequest`, call the model, log `ModelResponse`.
  4. If there are tool calls, run them **in order**:
     - `finish` → `Done` with its `answer`, and any later calls in the same turn are not run;
     - an unknown name or unparseable arguments → `ToolResult { is_error: true }` with the reason, and no tool runs;
     - log `ToolCall`/`ToolResult`, and pass each result through `cap(result_chars)`.
  5. If there are no tool calls and the text is non-empty → `Done` with the text.
  6. If there are no tool calls and the text is empty → append a user nudge, once: "Reply with a tool call, or call finish with your answer." A second empty reply → `Blocked`.
  7. `Finish::Refusal` → `ModelError`.
- **The blocked answer** is: "Stopped: <reason>. Last actions: <the last 3 tool calls with ok/error>." It never claims success.
- **The assistant message** appended to the history keeps its `reasoning` text.
- The `End` event holds the status and the stats.

- [ ] **Step 1: Write the failing tests** (scripted fake model):

```rust
#[tokio::test] async fn finish_tool_ends_done_with_answer()
#[tokio::test] async fn text_only_reply_ends_done()
#[tokio::test] async fn malformed_arguments_become_tool_error()        // args "{\"path\": " -> next request contains ToolResult is_error naming the parse error; run continues to finish
#[tokio::test] async fn unknown_tool_becomes_tool_error()
#[tokio::test] async fn iteration_budget_ends_blocked()                // model always calls list_dir; max_iterations=3 -> Blocked, model_calls == 3, answer starts "Stopped:"
#[tokio::test] async fn deadline_ends_blocked()                        // deadline_s=1, fake model sleeps 600 ms per call -> Blocked
#[tokio::test] async fn cancel_ends_cancelled_and_logs_cancel_event()
#[tokio::test] async fn calls_after_finish_in_same_turn_are_not_run()  // [finish, write_file] -> file not written
#[tokio::test] async fn reasoning_is_kept_in_history()
#[tokio::test] async fn events_are_logged_in_order()                   // Goal, ModelRequest, ModelResponse, ToolCall, ToolResult, ..., End
```

- [ ] **Step 2:** Run `cargo test -p lm-core`. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run the tests plus fmt and clippy. Expected: PASS.
- [ ] **Step 5:** Commit: `harness: agent loop with budgets, deadline and cancel`.

### Task 12: The `labmate` CLI

**Files:**
- Create: `harness/crates/lm-cli/src/{main.rs, run.rs, chat.rs, trace.rs, paths.rs}`
- Test: `harness/crates/lm-cli/tests/cli.rs` (`assert_cmd` + a wiremock OpenAI server scripted per test)

**Interfaces:**
- Consumes: everything above.
- **`labmate run <GOAL> [--workspace DIR] [--model NAME] [--config DIR] [--store PATH] [--json]`:**
  - **Defaults:**
    - `--workspace`: the current directory;
    - `--config`: `$LABMATE_CONFIG`, else `~/.labmate/config`;
    - `--store`: `$LABMATE_STORE`, else `~/.labmate/store/events.db`;
    - `--model`: the `default_model` key in `harness.toml`.
  - `--json` prints exactly the harness-contract object from Task 2 on stdout; logs go to stderr.
  - **Exit codes:** 0 done, 1 blocked, 2 usage or config error, 3 model error, 130 cancelled.
  - SIGINT or SIGTERM triggers the cancel token.
- **`labmate chat [--workspace] [--model] [--config] [--store]`:** reads goals line by line from stdin and keeps one history across them; prints answers; `/quit` exits.
- **`labmate trace [SESSION] [--store PATH]`:** prints the session's timeline, one line per event: `seq  +t.s  kind  summary`, where summary is the model name and tokens, the tool name and ok/error, or the end status. With no SESSION it prints the latest session.

- [ ] **Step 1: Write the failing tests:**

```rust
#[test] fn run_json_writes_file_and_reports_done()   // mock model: write_file(hello.txt,"hi") then finish("ok") -> exit 0, JSON status "done", answer "ok", file exists, tool_calls == 2
#[test] fn blocked_run_exits_1()                       // mock model loops list_dir; harness.toml max_iterations=2
#[test] fn bad_model_name_exits_2_with_message()
#[test] fn terminal_model_error_exits_3()
#[test] fn sigint_exits_130_and_logs_cancel()          // mock model delays 30 s; send SIGINT after 500 ms (unix only) -> exit 130 within 3 s; trace shows Cancel then End
#[test] fn trace_prints_latest_session()
#[test] fn chat_keeps_history_across_lines()            // two lines; second mock request contains the first goal and answer
```

- [ ] **Step 2:** Run `cargo test -p lm-cli`. Expected: FAIL.
- [ ] **Step 3:** Implement with `clap` derive and `tokio::signal`.
- [ ] **Step 4:** Run `cargo test --workspace` plus fmt and clippy, then `cargo build --release`. Expected: PASS, and `target/release/labmate --help` lists `run`, `chat` and `trace`.
- [ ] **Step 5:** Commit: `harness: labmate run, chat and trace`.

### Task 13: Wire the benchmark to the harness, write the decision log, stop before spending

**Files:**
- Modify: `harness/bench/labbench/runner.py` (a `--harness labmate` preset that resolves to `harness/target/release/labmate --config harness/config`; `e1` uses `e1.prepare` and `e1.check`)
- Create: `harness/README.md`
- Create: `harness/docs/decisions/001-rewrite-from-scratch.md`, `002-rust-over-typescript.md`, `003-native-json-tools.md`, `004-thinking-budget-on-every-request.md`, `005-claude-for-plumbing-tests.md`
- Test: `harness/bench/tests/test_labmate_adapter.py`

**Interfaces:**
- **Each decision file:**
  - title;
  - date;
  - question;
  - options with trade-offs;
  - pick, and who made it, with Zach's words where he gave them;
  - measurement: "none yet" or a link to a run.
  - 005 records Zach's 2026-12-04 ask, "Not the Claude API I mean headless claude that I already pay for":
    - plumbing tests use `claude -p` on his plan;
    - its runs are plumbing checks only, never in the benchmark table;
    - known gaps: no output cap, tool calls through JSON instead of native tool calling, and his global `CLAUDE.md` may still reach the model because `--bare` needs an API key.
- **README:**
  - what Labmate's new harness is;
  - build and run (`cargo build --release`, `labmate run`);
  - config files;
  - the benchmark and how to run it;
  - a results table, empty for now, with the stage column;
  - links to the design, this plan and the decisions.

- [ ] **Step 1: Write the failing test** `test_labmate_adapter_against_mock`. It starts a tiny Python OpenAI-compatible mock server on a free port that scripts `write_file` of the known g1 fix and then `finish`. It points a temp `models.toml` at the mock, runs `bench/run.py run --harness labmate --goals g1 --trials 1`, and expects one row with `check.pass == true` and `harness.model_calls == 2`.
- [ ] **Step 2:** Run `python -m pytest harness/bench/tests/test_labmate_adapter.py -q`. Expected: FAIL.
- [ ] **Step 3:** Implement the adapter and write the README and decision files.
- [ ] **Step 4:** Run `python -m pytest harness/bench/tests -q` and `cargo test --workspace` (from `harness/`). Expected: PASS.
- [ ] **Step 5:** Commit: `bench: drive labmate; README and decisions 001-005`.
- [ ] **Step 6: Plumbing smoke run on Zach's plan** (no money). Run `python bench/run.py run --harness labmate --model claude-code-haiku --goals g1,g3,g4,g5 --trials 1 --plumbing --out bench/runs/smoke-<date>`.
  - g2 and e1 are skipped: SearXNG only runs on the pod, and e1 is too long for a smoke test.
  - Expected: every trial exits with a status and a trace.
  - Passes are informative but not required.
  - Fix any plumbing bug found test-first before reporting.
- [ ] **Step 7: STOP.** Report to Zach:
  - the test counts;
  - the smoke run's per-goal results and any bugs it found;
  - the projected cost of the next step, the S1 benchmark run on a pod: Qwen, g1-g5 × 5, about 2 h at $0.69-1.09/h, with a hard stop.

  Don't run it without his go.
