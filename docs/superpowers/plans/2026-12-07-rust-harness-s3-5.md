# S3.5: What Context Trim Keeps, Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Stage-1 trim stops masking the task's own files and small reads, names the file in every stub, and the bench can run and measure a two-arm e1 comparison.

**Architecture:** `trim` takes a `TrimRules` value (keep-recent count, a read floor, the workspace to strip from stubs, the kept paths). A new `keep.rs` tracks the kept files (goal-named, then edited) and renders their current text from disk into the context note at each stage-1 pass and after a stage-2 summary. The bench gains a band sets file, a two-arm plan and a `churn` command that measures re-reads from the traces.

**Tech Stack:** Rust 2024 workspace in `harness/` (crates `lm-core`, `lm-tools`), Python bench in `harness/bench` (pytest).

**Spec:** `docs/superpowers/specs/2026-12-07-trim-keeps-design.md` (approved by Zach 2026-12-07). Background: `harness/docs/decisions/010-context-trim-then-summary.md`.

## Global Constraints

- Work on branch `labmate-rs` in `/Users/zachstallbohm/Work/Labmate/.claude/worktrees/labmate-rs`. The base is `7f3e10f` (the S2.5 merge), where `cargo test --workspace` passes 427 tests with 0 failures.
- From `harness/`, every task ends green on: `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check`. Bench tasks also run `python -m pytest bench -q` from `harness/`.
- Commit with `git -c user.email=7896387+Satokaheni@users.noreply.github.com commit`. End every message with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Stage by exact path. Never push, never `git stash`, never `git add -f` anything under `.superpowers/`.
- Leave the untracked files at the repo root alone (`CONDITIONAL_GATES_VERIFICATION.md`, `F3_RESOLUTION.md`, `dataset-generation-agent-harnesses/`, `docs/branch-architecture.md`, the 2026-06 plans).
- Never run a git command in `~/Work/optcg-ai`. Never run code from `~/Work/prime-agent` or `~/Work/deepseek-harness`.
- The e1 engine copy is private: no test, fixture or commit may contain or depend on it, or on `$LABMATE_BENCH_DIR`.
- `context.enabled = false` must still send history unchanged (the S2 configuration stays exact).
- `STUB_PREFIX` stays `[dropped to save context:` (the loop guard, the bench and old traces depend on it).
- Values from the spec: `keep_files = true`, `keep_files_share = 0.30`, `min_read_chars = 2000`. Defaults stay `compact_at = 0.70`, `compact_to = 0.45`. The band arm is `compact_at = 0.85`, `compact_to = 0.55`.
- No new crate or Python dependencies.
- The plan stops before any pod run. The run needs Zach's go after a cost quote.

## Review Focus

1. A kept file deleted, or turned unreadable, mid-run: the block leaves it out and the run goes on (test in Task 2).
2. Goal mentions that are not kept files: a file that does not exist yet, a path outside the workspace, a directory with a file-like name (test in Task 2).
3. A pass that masks nothing but retired the old note: the note, with its kept files, must come back, or the kept files vanish (test in Task 3).
4. Kept files that nearly fill the target: the trim target saturates at 0, with no underflow or panic (test in Task 3).
5. A read path outside the workspace: its stub shows the path as written (test in Task 1).

---

### Task 1: Trim rules, read floor, and stubs that name the file

**Files:**
- Modify: `harness/crates/lm-core/src/context.rs` (`TrimReport`, `stub_for`, `trim`)
- Modify: `harness/crates/lm-core/src/config.rs` (`ContextConfig`)
- Modify: `harness/crates/lm-core/src/guards.rs` (add `workspace_relative`)
- Modify: `harness/crates/lm-core/src/agent.rs` (`CtxRun::trim_pass` builds the rules; `read_paths` stores workspace-relative paths)
- Modify: `harness/config/harness.toml` (`[context]`)
- Test: `harness/crates/lm-core/tests/context.rs`, `harness/crates/lm-core/tests/config.rs`

**Interfaces:**
- Produces:
  ```rust
  // context.rs
  pub struct TrimRules<'a> {
      pub keep_recent: usize,
      /// `read_file` and `read_symbol` results shorter than this are never masked.
      pub min_read_chars: usize,
      /// The workspace path; every `"{workspace}/"` is removed from the arguments a stub shows.
      pub workspace: &'a str,
      /// Workspace-relative paths whose current text the context note holds.
      pub kept: &'a [String],
  }
  impl TrimRules<'static> {
      /// `keep_recent` only: no floor, no workspace, no kept paths (S3's behaviour).
      pub fn keep_recent(n: usize) -> TrimRules<'static>;
  }
  pub fn trim(history: &mut [Message], goal_start: usize, rules: &TrimRules, target: u64,
              estimate: &dyn Fn(&[Message]) -> u64, read_paths: &HashMap<String, String>) -> TrimReport;
  // TrimReport gains:
  pub floor_spared: usize,
  // guards.rs
  /// `path` relative to the workspace, lexically normalized; `None` when it leaves the workspace.
  pub fn workspace_relative(ws: &Path, path: &str) -> Option<String>;
  // config.rs, ContextConfig gains (serde default 2000):
  pub min_read_chars: usize,
  ```
- `read_paths` values become `workspace_relative(ws, path)`, or the path as written when that is `None`. `Guards::forget_read` already resolves relative paths against the workspace.

- [ ] **Step 1: Write the failing tests** in `tests/context.rs`. `ws = "/ws"`. Results come from `result(id, content)`, with a matching `assistant(vec![call(id, name, args)])`, as the existing helpers build them. Expected stub text, verbatim:

  | Test | Setup | Assertion |
  |---|---|---|
  | `trim_never_masks_a_read_under_the_floor` | One old `read_file` result of 1,999 chars and one old `big_tool` result of 1,999 chars; `min_read_chars: 2000`, `keep_recent: 0`, target 0 | The read's content is unchanged, the other is a stub, `report.floor_spared == 1` |
  | `read_symbol_counts_as_a_read_for_the_floor` | The same with `read_symbol` | `floor_spared == 1` |
  | `read_stub_names_the_relative_path_and_range` | `read_paths {c1: "src/a.rs"}`, args `{"path":"/ws/src/a.rs","offset":200,"limit":200}`, content 3,000 chars | `== "[dropped to save context: read_file(src/a.rs, lines 200-399) returned 3000 chars; call it again if you need it]"` |
  | `read_stub_ranges` | Args with no offset or limit / `offset` 50 only / `limit` 80 only | The part inside the parentheses is `src/a.rs` / `src/a.rs, from line 50` / `src/a.rs, lines 1-80` |
  | `stub_of_a_kept_file_points_at_the_note` | `kept: &["src/a.rs".into()]` | Ends with `returned 3000 chars; its current text is in the latest context note]` |
  | `stub_strips_the_workspace_from_other_arguments` | `shell` args `{"command":"cd /ws/engine && cargo test"}` | Contains `shell({"command":"cd engine && cargo test"})` |
  | `read_stub_outside_the_workspace_shows_the_path_as_written` | `read_paths {c1: "/elsewhere/b.rs"}`, args path `/elsewhere/b.rs` | Contains `read_file(/elsewhere/b.rs)` |

  In `tests/config.rs`, `context_min_read_chars_defaults_and_parses`: the default is 2000, and `[context] min_read_chars = 500` parses to 500.

- [ ] **Step 2: Run them, expect failure.** From `harness/`, run `cargo test -p lm-core --test context --test config`. Expected: compile errors (no `TrimRules`, no `min_read_chars`).

- [ ] **Step 3: Implement.**
  - `trim` reads `rules.keep_recent` where it used the parameter.
  - In the masking loop, a result whose call is `read_file` or `read_symbol` and whose content is shorter than `rules.min_read_chars` is skipped and counted in `floor_spared`. Only results visited before the estimate reaches the target are counted.
  - `stub_for` takes the rules and the call's read path, and returns the formats in the table:
    - For a `read_file` with a path in `read_paths`: the path, then the range from `offset` and `limit` (lines `o` to `o+l-1`; `from line o`; `lines 1-l`).
    - For any other call: the arguments with every `"{workspace}/"` removed, then the first 80 chars, as today.
    - A path in `rules.kept` ends with `; its current text is in the latest context note]`. Every other stub ends with `; call it again if you need it]`.
  - `CtxRun::trim_pass` passes `TrimRules { keep_recent: cfg.keep_recent, min_read_chars: cfg.min_read_chars, workspace: <ws as str>, kept: &[] }`. `CtxRun` gains a `workspace: String` field, set in `drive` from `ws`.
  - Add `min_read_chars = 2000` to `[context]` in `config/harness.toml`, with a one-line comment.

- [ ] **Step 4: Update the existing tests the change touches.**
  - Every direct `trim(..., n, ...)` call becomes `&TrimRules::keep_recent(n)`.
  - Stub-text assertions take the new format. In `masked_read_is_forgotten_by_read_before_edit`, the read stub must contain `read_file(a.txt)`.
  - A test whose read is under 2,000 chars and expects it masked gets `c.context.min_read_chars = 0` in its config. Do not change what any test checks.

- [ ] **Step 5: Run the gate.** From `harness/`, run `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --check`. Expected: all pass, with the new tests among them.

- [ ] **Step 6: Commit** `harness: trim rules, a read floor and stubs that name the file`, staging the files above by path.

---

### Task 2: `KeptFiles`: which files are kept, and their current text

**Files:**
- Create: `harness/crates/lm-core/src/keep.rs`; register it with `pub mod keep;` in `harness/crates/lm-core/src/lib.rs`
- Modify: `harness/crates/lm-core/src/guards.rs` (make `resolve_in_workspace` and `file_hash` `pub(crate)`)
- Modify: `harness/crates/lm-tools/src/fs.rs` (extract the numbering that `ReadFile::call` does)
- Test: `harness/crates/lm-core/tests/keep.rs`

**Interfaces:**
- Consumes: `guards::file_mentions(goal: &str) -> Vec<String>` and `workspace_relative` (Task 1).
- Produces:
  ```rust
  // lm-tools/src/fs.rs: ReadFile::call uses it, so a read and a kept copy render the same way.
  /// Lines `offset..offset+limit` (1-based) as "{:>6}\t{line}", joined by "\n".
  pub fn numbered(text: &str, offset: usize, limit: usize) -> String;

  // lm-core/src/keep.rs
  /// Starts the header line of each kept file in a note: "[kept file: {path}, {n} lines]".
  pub const KEPT_HEADER: &str = "[kept file: ";
  pub struct KeptBlock {
      /// Note text to append; empty when no file is kept or listed.
      pub text: String,
      /// (workspace-relative path, chars of its numbered text) for each file whose text the block holds.
      pub kept: Vec<(String, usize)>,
      /// (path, chars) for each kept file listed by path only, over the budget.
      pub listed: Vec<(String, usize)>,
  }
  pub struct KeptFiles { /* workspace, named, changed (most recent first), whole_reads */ }
  impl KeptFiles {
      /// Files the goal names that exist (as files) in the workspace now, in goal order.
      pub fn new(goal: &str, workspace: &Path) -> KeptFiles;
      /// After each tool call. `shown` is the result as it entered history (after the cap).
      /// A changed `write_file`/`edit_file` (not an error, `meta.changed == true`) moves its file to the
      /// front of the changed list. A `read_file` whose `shown` equals `numbered(current text, 1, usize::MAX)`
      /// records `call_id` as a whole read of that file, with the file's hash.
      pub fn observe(&mut self, call_id: &str, name: &str, args: &Value, out: &ToolOutput, shown: &str);
      /// The kept paths: goal-named first, then changed files not already named, most recent first.
      pub fn paths(&self) -> Vec<String>;
      /// Each kept path's current text from disk, in `paths()` order. A file joins `kept` while the running
      /// total of numbered chars stays within `budget_chars`; otherwise it joins `listed`. A later, smaller
      /// file may still fit. A file is left out when an id in `recent` is a whole read of it whose hash
      /// matches the file now, or when it cannot be read as UTF-8 text.
      pub fn block(&self, recent: &[String], budget_chars: usize) -> KeptBlock;
  }
  ```
- Exact block text (with `\t` as in `numbered`). It holds the header paragraph, then each kept file, then the "Not kept" line only when `listed` is non-empty:
  ```
  Kept files: the harness keeps a current copy of each file below, as of this note. A file you edit after this note has changed; read it again before relying on it.
  [kept file: brief.md, 2 lines]
       1	line one
       2	line two
  Not kept (over the keep budget; read it when you need it): big.rs (40000 chars)
  ```
  Several listed files go on one line, separated by `, `.

- [ ] **Step 1: Write the failing tests** in `tests/keep.rs`, using a `tempfile` workspace:
  - `goal_named_existing_files_are_kept_in_goal_order`: files `brief.md` and `src/a.rs`, goal `"Read {ws}/brief.md first, then fix src/a.rs."` gives `paths() == ["brief.md", "src/a.rs"]`.
  - `mentions_that_are_not_existing_workspace_files_are_not_kept`: goal names `new.rs` (absent), `../outside.rs` (exists outside the workspace) and `notes.md` (a directory). `paths()` is empty.
  - `changed_files_follow_named_most_recent_first`: goal names `brief.md`. Observe changed edits of `a.rs`, then `b.rs`, then `a.rs`, and also an edit with `meta.changed == false` and an error edit of `c.rs`. `paths() == ["brief.md", "a.rs", "b.rs"]`.
  - `block_holds_current_numbered_text`: `brief.md` is `"line one\nline two\n"`. `block(&[], 100_000).text` contains the example's first three lines, and `kept == [("brief.md", <chars of numbered text>)]`.
  - `block_lists_files_over_the_budget_by_path`: named `big.rs` (40,000 chars numbered) and `small.md`, with a budget of 1,000. `big.rs` is in `listed`, `small.md` in `kept`, and the text contains `Not kept (over the keep budget; read it when you need it): big.rs (`.
  - `block_skips_a_file_whose_whole_current_read_is_recent`:
    - Observe `read_file` `c1` with `shown = numbered(text, 1, usize::MAX)`. `block(&["c1".into()], big)` leaves the file out.
    - After the file is rewritten on disk, it is in `kept` again.
    - A ranged read (`shown` a subset) never causes a skip.
  - `a_kept_file_deleted_mid_run_is_left_out`: delete `brief.md` after `new`. `block` holds neither `kept` nor `listed` for it, and does not panic.
  - `no_kept_files_gives_an_empty_block`: `text == ""`, with `kept` and `listed` empty.

- [ ] **Step 2: Run them, expect failure.** From `harness/`, run `cargo test -p lm-core --test keep`. Expected: compile error (no `keep` module).

- [ ] **Step 3: Implement** `numbered`, then `keep.rs`. `ReadFile::call` keeps its exact output; the existing `lm-tools` read tests prove it.

- [ ] **Step 4: Run the gate** (as in Task 1). Expected: all pass.

- [ ] **Step 5: Commit** `harness: KeptFiles, the task's files and their current text`.

---

### Task 3: Kept files in both stages, read-before-edit and the logs

**Files:**
- Modify: `harness/crates/lm-core/src/agent.rs` (`run` builds `KeptFiles`; `drive` takes it; `CtxRun` holds it; observe; `trim_pass`; `summarize`; the compaction events)
- Modify: `harness/crates/lm-core/src/context.rs` (`retire_notes`, `recent_results`, `Estimator::tokens_for`, `Estimator::chars_for`; `place_note` uses `retire_notes`)
- Modify: `harness/crates/lm-core/src/guards.rs` (`note_read`)
- Modify: `harness/crates/lm-core/src/config.rs` (`keep_files`, `keep_files_share`, validation)
- Modify: `harness/config/harness.toml`, `harness/README.md` (the `[context]` paragraph)
- Test: `harness/crates/lm-core/tests/context.rs`, `tests/config.rs`, `tests/guards.rs`

**Interfaces:**
- Consumes: `TrimRules` and `trim` (Task 1); `KeptFiles`, `KeptBlock` and `KEPT_HEADER` (Task 2).
- Produces:
  ```rust
  // context.rs
  /// Replaces the text of every earlier note with SUPERSEDED; true when it replaced any.
  pub fn retire_notes(history: &mut [Message]) -> bool;
  /// Call ids of the last `n` tool results, oldest first.
  pub fn recent_results(history: &[Message], n: usize) -> Vec<String>;
  impl Estimator {
      pub fn tokens_for(&self, chars: usize) -> u64;  // chars × ratio, rounded
      pub fn chars_for(&self, tokens: u64) -> usize;  // tokens ÷ ratio, rounded down
  }
  // guards.rs
  /// Records the file's current content as read (the note holds it): read-before-edit passes, and
  /// the file is no longer "forgotten". No-op when read_before_edit is off or the path does not resolve.
  pub fn note_read(&mut self, path: &str);
  // config.rs, ContextConfig gains (serde defaults true and 0.30):
  pub keep_files: bool,
  pub keep_files_share: f64,
  ```
- Config validation: `0.0 <= keep_files_share < compact_to`. Otherwise the error reads `context: need 0 <= keep_files_share < compact_to, got keep_files_share = {} and compact_to = {}`.

`trim_pass` does these steps, in this order:
1. `recent = recent_results(history, cfg.keep_recent)`. `block` is `kept.block(&recent, est.chars_for((keep_files_share * room.limit as f64) as u64))`, or an empty `KeptBlock` when there are no kept files.
2. `retired = retire_notes(history)`.
3. `trim(history, goal_start, &TrimRules { keep_recent, min_read_chars, workspace, kept: <paths of block.kept> }, target.saturating_sub(est.tokens_for(block.text chars)), ...)`.
4. `forget_read` for each unread path, then `forget_call` for each masked call (as today).
5. If anything was masked or `retired`:
   - place the note: `facts.note(count_masked(history))`, then `"\n\n"` and `block.text` when that is non-empty;
   - call `guards.note_read(path)` for each kept path;
   - set `last_pass_end` to the estimate after the note.
   `stats.compactions` still counts only passes that masked something. `manage` logs the trim event whenever the pass placed a note, so a pass that only put the note back logs `masked_results: 0`.
6. Return the report and the block. The trim and overflow compaction events add:
   - `"kept_files"`: `[{"path", "chars"}]`;
   - `"listed_files"`: the same shape;
   - `"floor_spared"`.

In `summarize`, after an applied summary:
- the note is `facts.summary_note()`, plus the block built after the replacement, then `"\n\n"`;
- `note_read` is called for each kept path;
- the summary event adds `kept_files` and `listed_files`.

`run` builds the kept files next to `Guards::new(&self.cfg.guards, goal, &ws)`: `KeptFiles::new(goal, &ws)` when `context.enabled && context.keep_files`, else `None`. `drive` takes `kept: Option<KeptFiles>` and moves it into `CtxRun`. Where each tool result is recorded, after `let content = cap(...)`, it calls `kept.observe(&tc.id, &tc.name, args, &out, &content)` when the args parsed.

- [ ] **Step 1: Write the failing tests.**
  - In `tests/context.rs`, using `Env`, `FakeModel` and `big_tool`, with a 12,000-token window, 2,000 kept for the reply, and `chars_per_token(2)`. Every brief file is at least 300 lines, so its read is over the floor.

    | Test | Setup | Assertions |
    |---|---|---|
    | `kept_files_ride_in_the_note_after_a_pass` | Goal `"Read brief.md, then work."`; read `brief.md` (`rd`), then `big_tool` until a pass, then finish | In the first request after the pass: `rd`'s result ends `its current text is in the latest context note]`; the last user message contains `[kept file: brief.md, 300 lines]` and the brief's line 300 in `numbered` form; `[kept file: brief.md` appears exactly once in the request |
    | `an_edited_file_is_kept_with_its_current_text` | Goal names nothing; `write_file new.rs "v1"`, `edit_file v1→v2`, `big_tool` until a pass | The note contains `[kept file: new.rs, 1 lines]\n     1\tv2` |
    | `the_note_copy_counts_as_read_for_read_before_edit` | Goal names `a.txt` (1,200 lines); read, then `big_tool` ×5 (the read is masked), then `edit_file a.txt` | The edit runs (the file changed); no `read_before_edit` guard event |
    | `a_pass_that_masks_nothing_still_puts_the_kept_files_back` | `keep_recent = 1`, no summary prompt. Pass 1 masks the big results; then reads of six small files (1,900 chars each, under the floor) grow the prompt past the trigger with nothing left to mask | A trim event with `masked_results == 0` follows the first; every request after pass 1 holds `[kept file: brief.md` exactly once |
    | `kept_files_off_sends_no_kept_block` | `c.context.keep_files = false`, the same script as the first test | No request contains `[kept file:` |
    | `summary_note_carries_the_kept_files` | Use the `summarizing` helper with a goal naming `brief.md`, read first | After the summary, the last user message holds the summary note and `[kept file: brief.md` |
    | `kept_files_near_the_target_do_not_underflow` | `compact_to = 0.45`, `keep_files_share = 0.44`, a brief whose numbered text is just under that budget (0.44 × 10,000 tokens at 2 chars per token, about 8,800 chars) | The run ends `Done` or `Blocked` without a panic; the first trim event's `kept_files` names `brief.md` |
    | `trim_event_logs_kept_and_floor` | As in the first test | The trim event payload has `kept_files == [{"path":"brief.md","chars":N}]`, `listed_files == []` and a numeric `floor_spared` |

  - In `tests/guards.rs`, `note_read_lets_a_forgotten_file_be_edited`: `forget_read("a.txt")`, then `note_read("a.txt")`, then `before_call("edit_file", a.txt …)` returns `None`.
  - In `tests/config.rs`, `context_keep_files_defaults_and_validation`:
    - the defaults are `true` and `0.30`;
    - `keep_files_share = 0.45` with `compact_to = 0.45` is rejected with the message above;
    - `-0.1` is rejected;
    - `0.0` is accepted.

- [ ] **Step 2: Run them, expect failure.** From `harness/`, run `cargo test -p lm-core --test context --test guards --test config`. Expected: compile errors, or failures for the missing behaviour.

- [ ] **Step 3: Implement** as the Interfaces block says.
  - Add `keep_files = true` and `keep_files_share = 0.30` to `[context]` in `config/harness.toml`, with one-line comments.
  - In `README.md`'s context-budget paragraph, add one sentence each on the kept files, the read floor and the stubs, and name the three keys.

- [ ] **Step 4: Run the gate** (as in Task 1). Also confirm `context_disabled_sends_history_unchanged` still passes. Expected: all pass.

- [ ] **Step 5: Commit** `harness: keep the task's files in the context note, in both stages`.

---

### Task 4: Bench: the band arm, the S3.5 plan and the churn measures

**Files:**
- Create: `harness/bench/plans/band-85-55.sets`, `harness/bench/plans/s35-e1.toml`
- Create: `harness/bench/labbench/churn.py`; modify `harness/bench/run.py` (a `churn` subcommand)
- Test: `harness/bench/tests/test_churn.py`, plus a plan-loading test in `harness/bench/tests/test_matrix.py`

**Interfaces:**
- Produces:
  ```python
  # labbench/churn.py
  STUB = "[dropped to save context:"
  KEPT = "[kept file: "
  def trial_churn(trial_dir: Path, brief: str = "E1_TASK.md") -> dict:
      """Re-read measures for one trial from trial_dir/events.db; paths are made relative to
      trial_dir/ws (resolved and as written, so absolute and relative names are one file)."""
  def churn_text(run_dirs: list[Path], goal: str | None = None, brief: str = "E1_TASK.md") -> str:
      """One line per trial, then one median line per run dir (arm)."""
  ```
  `trial_churn` keys:
  - `reads`: `read_file` calls.
  - `distinct_files`.
  - `rereads_after_mask`: a read of a path when, in the request just before the call, no live read result of that path is present and no kept block holds it, but an earlier read of it exists.
  - `kept_rereads`: a read of a path whose `[kept file: {path},` header is in that request.
  - `passes`: compaction events with `stage == "trim"`.
  - `summaries`: `stage == "summary"` and `applied`.
  - `tool_calls`, `edits` (`edit_file` and `write_file`).
  - `edits_brief_out_of_view`: an edit whose preceding request has neither a live read of the brief nor a kept block for it.
  - `peak_prompt` and `total_prompt`: from `model_response` `usage.prompt`.
  - `status`: from the `sessions` table if present, else `None`.

  The query is `select seq, kind, payload from events order by seq`, which works on both the store's schema and the tests' schema.
- `run.py churn <run_dir>... [--goal e1] [--brief E1_TASK.md]` prints `churn_text`.
- `band-85-55.sets`, verbatim:
  ```
  # The S3.5 band arm: trim starts at 0.85 of the prompt room and aims for 0.55.
  context.compact_at=0.85
  context.compact_to=0.55
  ```
- `s35-e1.toml`: model `qwen38-27b`, `seed = 3`, `trials = 6`. A comment header says what it runs and that it waits on Zach's go. Two arms, both `goals = ["e1"]`:
  - `s35-qwen-keep`: no sets file;
  - `s35-qwen-keep-band`: `sets_file = "band-85-55.sets"`.

- [ ] **Step 1: Write the failing tests** in `test_churn.py`. They build a synthetic `events.db` (`CREATE TABLE events(seq INTEGER PRIMARY KEY, kind TEXT, payload TEXT)`), in the style of `test_runner.py`'s `_events_db`:
  - `test_reread_after_mask_is_counted`: read `a.rs` (`c1`), then a request where `c1` is a stub and no kept block, then read `a.rs` (`c2`). `rereads_after_mask == 1`.
  - `test_read_while_note_holds_the_file_is_a_kept_reread`: the request holds a user message with `[kept file: a.rs, 3 lines]`. `kept_rereads == 1`, `rereads_after_mask == 0`.
  - `test_absolute_and_relative_paths_are_one_file`: reads of `{ws}/a.rs` and `a.rs` give `distinct_files == 1`.
  - `test_edit_with_brief_out_of_view_is_counted`: one edit with the brief's read stubbed and no kept block, one with a kept block. `edits_brief_out_of_view == 1`.
  - `test_passes_summaries_and_prompt_peaks`: two trim events, one applied summary, usages 10 and 30. The keys are 2, 1, 30 and 40.
  - `test_churn_cli_prints_a_median_line_per_arm`: `main(["churn", str(run_dir)])` returns 0, and the output has one trial line and one median line.

  In `test_matrix.py`, `test_s35_plan_loads`: `load_plan(<harness>/bench/plans/s35-e1.toml)` has two arms, the second's sets include `context.compact_at=0.85` and `context.compact_to=0.55`, and `trials == 6`.

- [ ] **Step 2: Run them, expect failure.** From `harness/`, run `python -m pytest bench/tests/test_churn.py bench/tests/test_matrix.py -q`. Expected: import errors, and a missing plan file.

- [ ] **Step 3: Implement** `churn.py`, the `run.py` subcommand and the two plan files.

- [ ] **Step 4: Check the script against real traces.** Run `python bench/run.py churn bench/runs/s3fix-qwen-on-2026-12-06 --goal e1`. Expected (the controller's measurements for decision 010):
  - `reads` 87, 68, 105, 52, 98, 74 for t1-t6;
  - `rereads_after_mask` within ±3 of 38, 28, 49, 13, 41, 29;
  - `edits_brief_out_of_view` 0, 3, 2, 24, 8, 0;
  - `kept_rereads` 0 everywhere.

  Report any larger gap rather than tuning the script to match. These run dirs are gitignored; the script only reads them.

- [ ] **Step 5: Run the gate.** From `harness/`, run `python -m pytest bench -q` plus the cargo gate. Expected: all pass.

- [ ] **Step 6: Commit** `bench: the S3.5 band arm, the two-arm e1 plan and the churn measures`.

---

## After the tasks (controller)

- Final whole-branch review on the most capable model, then one fix wave and a scoped re-review.
- Rebuild the release binary (`cargo build --release` in `harness/`), since the bench runs it.
- Run one local smoke: a short goal against a fake or stub server, if the bench has one, to see a kept block in a real trace.
- Record the work in the S3 SDD ledger and the rulings doc.
- Stop. The pod run (`bench/plans/s35-e1.toml`) waits on Zach's go after a cost quote and a hard stop.
