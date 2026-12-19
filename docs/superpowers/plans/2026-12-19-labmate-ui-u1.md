# Labmate UI, step U1: the chat app

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A Mac desktop app where Zach chats with the Rust harness: runs stream live, can be stopped and approved, and reopen after a restart.

**Architecture:** A Tauri 2 app in `app/` links the harness crates and runs the agent in its own process. Rust turns each run event into one typed `UiEvent`, for live runs and reopened chats alike. A React view draws whatever one reducer makes of those events.

**Tech Stack:** Rust (edition 2024), Tauri 2, React 19, TypeScript, Vite, CSS Modules, Vitest, ts-rs, wiremock.

**Spec:** `docs/superpowers/specs/2026-12-05-labmate-ui-design.md` (step U1 in its build order). U0's results: `docs/superpowers/results/2026-12-06-labmate-ui-u0.md`. The look: `docs/superpowers/specs/2026-12-05-labmate-ui-mockups/chat-screen.html`.

## What the real runs showed

The spec says the answer streams as it arrives. With today's harness it can't. Models hand in their answer as an argument of the `finish` tool, and the event stream carries only that call's name.

| In the bench runs so far | |
|---|---|
| Completed Qwen runs that ended with a `finish` call | 166 of 169 |
| Median length of that last call on research goals (g2) | 82 s, worst 151 s |
| On the code goals (g1, g3-g5) | 5-11 s |
| Mid-run replies that carry text beside their tool calls | 1,104 of 2,859 |

So Task 1 makes the harness stream tool-call arguments, and the app decodes the answer from them. The last row means the view must also show text between tool rows, which the spec doesn't mention.

## Calls

"Second view" is an independent Sonnet reviewer that never saw my picks.

| | Call | Second view |
|---|---|---|
| A | **Agent setup moves from `lm-cli` to `lm_core::setup`,** so the app and the CLI build the same agent. lm-core already has every dependency, so no Cargo file changes. | Same move, but into a new crate. That changes `Cargo.lock`, which the spec wants left alone. |
| B | **One Rust mapper makes typed `UiEvent`s** for live and reopened chats. It never sends the history inside `model_request`, and it caps tool output at 4,000 characters. | Same |
| C | **Nothing is kept between messages.** Each message resumes the conversation from the store and reads the config again. | Keep it in memory. But its own fifth risk, config edits not reaching a running app, goes away with this pick. |
| D | **One recovery path.** After lag or a view reload, replay the running turn from the store, then go live. | Same |
| E | **A queued message goes only after a run ends `done`.** After a stop, a block or a model error it returns to the input box. The spec says it "goes once the run ends"; this narrows that. Claude Code does the opposite after Esc: it sends the queued message right away. dsh keeps the queue after a stop until something wakes it, and prime-agent suspends it until the user resumes. | Same rule. I first had `blocked` send it too, and took this one. |
| F | **Finished runs get `content-visibility: auto`.** U0 measured about 1/4 of the WebKit CPU with it. No virtualised chat. | Same |
| G | **Trace tab, Runs, Settings and the right panel stay hidden** until they work. Light/dark/system sits at the foot of the sidebar. | Same, with a small theme-only Settings window |
| H | **No config folder: a setup screen asks for one** and the app remembers it. The app never writes a config. Zach's Mac has no `~/.labmate/config` today, so this is his first launch. | Also offer to create one from defaults. Left out: a copy would drift from the one the benchmark reads. |
| I | **Quitting during a run asks first,** then stops it and waits for the save. | Its suggestion |
| J | **The model is checked before a message is sent.** If nothing answers, no turn starts: a banner with Retry, and the text stays in the box. | Asked for a probe, and for Retry not to repeat the message |
| K | **Branch `labmate-app`, off `labmate-rs`.** Task 1 touches only `harness/`, so it can merge on its own if S4 starts first. | Same split |

**No benchmark run for the harness changes.** Task 1 changes what is announced while a reply streams, not the reply, the requests or the config. Its tests prove that: same `config_hash`, same request bodies, existing tests still passing.

## Global Constraints

- **Location:** branch `labmate-app`, worktree `.claude/worktrees/labmate-app`, cut from `labmate-rs`. App code is under `app/`; harness changes happen only in Task 1.
- **`harness/Cargo.toml` and `harness/Cargo.lock` are never changed.**
- **`labmate run`, `labmate chat` and the benchmark behave exactly as before.**
- **npm pins (exact):** react and react-dom 19.3.1, @tauri-apps/api 2.13.0, @tauri-apps/cli 2.13.1, @tauri-apps/plugin-dialog 2.9.0, vite 8.4.4, typescript 7.1.2, vitest 5.1.2, @vitejs/plugin-react 6.3.1, shiki 4.6.1, katex 0.19.1, react-markdown 10.1.0, remark-gfm 4.0.1, remark-math 6.0.0, rehype-katex 7.0.1, lucide-react 1.94.0, @fontsource-variable/jetbrains-mono 5.3.1, @testing-library/react 16.3.3, jsdom 31.3.0.
- **Crate pins (exact):** tauri 2.13.1, tauri-build 2.8.1, tauri-plugin-dialog 2.9.0, tauri-plugin-opener 2.7.3, ts-rs 12.0.1. Not the Tauri 3 alphas.
- **Lockfiles are tracked.** The root `.gitignore` drops `package-lock.json`, so `app/.gitignore` re-includes it with `!package-lock.json`. Never `git add -f`.
- **Colours:** every colour is a variable in `app/ui/src/styles/tokens.css`, with the spec's values. No hex, `rgb()` or named colour anywhere else.
- **Only `app/ui/src/api/tauri.ts` imports `@tauri-apps/*`.**
- **No source file over 350 lines.** The old frontend's 2,087-line screen is the anti-example.
- **The app makes no model calls of its own and loads nothing from the network.**
- **A run's status comes only from its `end` event.** A turn without one is shown as "No end recorded", never as failed or stopped.
- **`~/Work/deepseek-harness` is read-only:** ideas only, no code, no brand assets, never run.
- **The spike `~/Work/labmate-ui-spike` is ours:** its `scroll.ts`, `blocks.ts`, `highlight.ts`, `Markdown.tsx`, frame batcher and frame meter may be copied and adapted.
- **Git:** commit as `git -c user.email=7896387+Satokaheni@users.noreply.github.com`, stage by exact path, end messages with a Co-Authored-By line naming the writing model. No push, stash, reset or branch switch.
- **Per task (Labmate's CLAUDE.md):** Haiku implements, Opus judges, with `react-doctor` run before the judge on tasks that touch React. An Opus whole-branch review closes the build.

## Review Focus

1. **A web page the model read tells it to write an image or link that leaks data.** Nothing loads, and no link opens without a click. (Task 7)
2. **The app is opened from Finder, not a terminal.** `shell` and `run_tests` still find `cargo`, `pytest` and `claude`. (Task 5)
3. **The window reloads, or the app quits, while a run waits for approval.** A reload shows the card again; quitting asks, stops the run and saves it. (Tasks 4 and 5)
4. **The same conversation is continued in the CLI during an app run.** The app says the turn wasn't saved; it doesn't look saved. (Tasks 4 and 9)
5. **The workspace folder was moved or deleted since the chat was made.** The chat still opens and reads; sending explains which folder is missing. (Tasks 4 and 9)

## File Structure

```
app/
  README.md  check.sh  .gitignore
  src-tauri/                 its own Cargo workspace
    src/main.rs  lib.rs      start-up, state, quit handling
    src/commands.rs          thin #[tauri::command] wrappers
    src/ui_event.rs          the event types and the mapper
    src/sessions.rs          start, stop, answer, attach, open, list, rename, delete
    src/pump.rs              run events -> the view, with catch-up from the store
    src/approvals.rs         the approver behind the approval card
    src/models.rs            the model list and the "does it answer" check
    src/settings.rs          settings.json
    src/files.rs             file search for @ mentions
    src/env_path.rs          PATH from the login shell
    tests/                   the same code, driven without a window
  ui/src/
    api/{types,tauri,replay}.ts      one interface, two implementations
    bindings/                        generated by ts-rs, committed
    state/{reducer,store,batcher}.ts
    chat/  composer/  sidebar/  shell/      components, each with a CSS Module
    styles/{tokens,base}.css
    fixtures/                        recorded event streams
```

---

### Task 1: Harness seams

**Files:**
- Create: `harness/crates/lm-core/src/setup.rs`
- Modify: `harness/crates/lm-core/src/{lib,agent,finish}.rs`, `harness/crates/lm-cli/src/{run,chat,conversations,trace,main}.rs`, `harness/crates/lm-model/src/{types,openai}.rs`, `harness/crates/lm-store/src/conversations.rs`, `harness/README.md` (the embedder section)
- Delete: `harness/crates/lm-cli/src/paths.rs` (its two functions move)
- Test: `harness/crates/lm-core/tests/setup.rs`, plus the existing files for `openai`, `conversation`, `events` and the store

**Interfaces (Produces):**

```rust
// lm_core::setup
pub struct SetupOptions {
    pub workspace: Option<PathBuf>, pub model: Option<String>,
    pub config_dir: PathBuf, pub store_path: PathBuf,
    pub deadline_s: Option<u64>, pub sets: Vec<String>,
    pub permission: Option<PermissionMode>, pub default_mode: PermissionMode,
    /// Replaces the model's `turn_budget` for this agent. `None` keeps it.
    pub turn_budget: Option<u32>,
    pub resume: Option<String>,
}
pub struct Setup { pub agent: Agent, pub workspace: PathBuf, pub mode: PermissionMode, pub resumed: Option<ConversationRow> }
pub struct SetupError(pub String);                         // Display is the message alone
pub fn setup(o: &SetupOptions) -> Result<Setup, SetupError>;
pub fn config_dir(flag: Option<PathBuf>) -> PathBuf;       // moved from lm-cli's paths.rs
pub fn store_path(flag: Option<PathBuf>) -> PathBuf;
// lm_core::agent
pub struct RunResult { /* as now */ pub saved: bool }      // true only when finish_turn returned Ok(true)
// lm_model::Delta gains
ToolCallArgs { index: usize, fragment: String }            // raw JSON text, after that call's ToolCallStart
// lm_core::finish (now a public module)
pub struct AnswerStream;                                   // Default
impl AnswerStream { pub fn push(&mut self, fragment: &str) -> String }   // the newly decoded answer text
// lm_store
pub struct TurnRow { pub session: SessionId, pub turn: u32, pub goal: String, pub status: String, pub started_at: f64 }
impl Store { pub fn turns(&self, id: &ConversationId) -> Result<Vec<TurnRow>, StoreError> }  // by turn
```

- [ ] **Step 1: Record the baseline.** `cargo test --workspace` in `harness/` (expected 457 passed). Save one wiremock request body and one `config_hash` from an existing CLI test run, to compare in Step 6.
- [ ] **Step 2: Failing tests for setup.** `setup_builds_the_same_agent_as_the_cli_did` (the `config_hash` equals the saved one); `a_turn_budget_reaches_the_request` (body has `thinking_budget_tokens: 512`); `a_turn_budget_on_a_claude_cli_model_is_an_error`; `a_missing_workspace_names_the_folder`.
- [ ] **Step 3: Move `setup`, `open_store`, `find_conversation`, `config_dir` and `store_path`** into `lm_core::setup`. lm-cli keeps `Common` (clap) and maps it to `SetupOptions`. Every CLI message stays byte-identical, so `tests/cli.rs` passes unmodified.
- [ ] **Step 4: Failing tests for the stream.**
  - `arguments_stream_after_the_start`: chunks `{"ans`, `wer":"hi"}` give `ToolCallStart`, then two `ToolCallArgs` whose fragments join to the stored `arguments`. A chunk with both name and arguments gives the start first.
  - `a_dropped_attempt_restarts`: args, then `Restart`, then args again.
  - `AnswerStream`: pushing `{"answer":"a\nb \"q\" é 😀"}` one byte at a time joins to the string serde_json decodes; an escape or surrogate pair split across pushes is held until complete; a key before `answer` is skipped; a non-string `answer` gives nothing.
- [ ] **Step 5: Implement the deltas, `AnswerStream`, `saved` and `turns`.** Test `saved` with `a_turn_that_lost_the_race_is_not_saved` (move the conversation on from a second `Store` during the run) and `a_normal_turn_is_saved`. `claude_cli` sends no `ToolCallArgs`: it has no partial output.
- [ ] **Step 6: Prove nothing else moved.** The saved request body and `config_hash` are identical; `cargo test --workspace` passes; clippy `-D warnings` and fmt are clean; `pytest bench/tests -q` passes (286); `git diff --stat` shows no Cargo file.
- [ ] **Step 7: README.** In the embedder section, add the `ToolCallArgs` rule and `RunResult::saved`.
- [ ] **Step 8: Commit** `harness: shared agent setup, streamed tool-call arguments, saved flag`.

---

### Task 2: The app's scaffold and look

**Files:** Create `app/{README.md,check.sh,.gitignore}`, `app/src-tauri/{Cargo.toml,Cargo.lock,build.rs,tauri.conf.json,capabilities/default.json,icons/*,src/main.rs,src/lib.rs}`, `app/ui/{package.json,package-lock.json,tsconfig.json,vite.config.ts,index.html}`, `app/ui/src/{main.tsx,App.tsx}`, `app/ui/src/shell/{Frame.tsx,Mark.tsx,theme.ts}`, `app/ui/src/styles/{tokens.css,base.css}`

**Interfaces (Produces):** `Frame({ sidebar, header, children })`; `applyTheme(t: 'system' | 'light' | 'dark')`, which sets `data-theme` on `<html>`; `Mark({ size, spinning })`.

- [ ] **Step 1: Scaffold.** Product name `Labmate`, identifier `dev.labmate.app`, window 1280x820 (minimum 720x480). Lib crate `labmate_app`; path dependencies on the four `lm-*` crates.
- [ ] **Step 2: macOS window.** Inset title bar (`titleBarStyle: Overlay`, hidden title), translucent sidebar, drag region across the top. Other systems get a plain sidebar and the standard title bar.
- [ ] **Step 3: Lock the webview down.** `withGlobalTauri: false`. CSP: `default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; font-src 'self' data:; connect-src ipc: http://ipc.localhost; script-src 'self'`. Set `dangerousDisableAssetCspModification: ["style-src"]`, because Tauri's added nonce would switch `'unsafe-inline'` off and break KaTeX and Shiki styles. Capabilities: `core:default`, window dragging and `dialog:allow-open`. Nothing for files, shell or opener.
- [ ] **Step 4: `tokens.css`** holds the spec's whole table for both themes, applied by `data-theme`, and by `prefers-color-scheme` when it is `system`. It also holds the type sizes, radii, shadows and motion times. Under `prefers-reduced-motion`, animation is off.
- [ ] **Step 5: `Mark`** is the orbit glyph redrawn from tokens (ring, body, accent dot), based on `services/frontend`'s `LabmateMark.tsx`. The app icon comes from the same drawing.
- [ ] **Step 6: Tests.** `no_colours_outside_tokens` (scans `ui/src` for hex, `rgb(`, `hsl(` and named colours); `only_the_tauri_api_file_imports_tauri`; `no_file_is_over_350_lines`; `applyTheme` sets and clears `data-theme`.
- [ ] **Step 7: `check.sh`** runs, and stops at the first failure of: cargo fmt, clippy `-D warnings` and test; a clean `git diff` on `ui/src/bindings`; `tsc --noEmit`; `vitest run`; `vite build`.
- [ ] **Step 8:** `npm run tauri dev` opens the empty three-part window in both themes. Save a screenshot of each in the report. Commit `app: scaffold, tokens, window`.

---

### Task 3: Typed events

**Files:** Create `app/src-tauri/src/ui_event.rs`, `app/src-tauri/examples/record.rs`, `app/ui/src/bindings/*.ts` (generated), `app/ui/src/fixtures/*.json`. Test: `app/src-tauri/tests/ui_event.rs`

**Interfaces (Produces),** all `Serialize + TS`, with every integer exported as `number`:

```rust
/// `at` is when the event was stored, or sent if it is live only (seconds since 1970).
pub struct UiEnvelope { pub conversation: String, pub session: String, pub turn: u32, pub seq: Option<i64>, pub at: f64, pub event: UiEvent }

#[serde(tag = "type", rename_all = "snake_case")]
pub enum UiEvent {
    // from stored events
    TurnStarted { goal: String, workspace: String, model: String, permission_mode: String },
    ModelCall { summary: bool },                              // a model_request with a `purpose` is a summary
    ModelReply { summary: bool, text: String, reasoning: Option<String>, calls: Vec<CallView>, answer: Option<String>,
                 elapsed_ms: u64, prompt_tokens: u64, completion_tokens: u64, reasoning_tokens: u64 },
    ToolStarted { id: String, call: CallView },
    ToolDone { id: String, ok: bool, duration_ms: u64, preview: String, chars: u64, cut: bool, facts: Facts },
    Guard { guard: String, action: String, message: String },
    ApprovalAsked { call_id: String, tool: String, command: String, folder: String, covers: Option<String> },
    ApprovalAnswered { call_id: String, answer: String, waited_ms: u64 },
    Compacted { stage: String },
    Budget { reason: String },
    Cancelled,
    Ended { status: String, answer: String, elapsed_s: f64, tool_calls: u32, guard_refusals: u32, tokens: u64 },
    // live only
    ReasoningDelta { text: String }, TextDelta { text: String }, AnswerDelta { text: String },
    CallDrafted { index: u32, name: String }, Restarted,
    RunClosed { saved: bool },                                // last event of every run
}
pub struct CallView { pub id: String, pub name: String, pub label: String, pub detail: String, pub added: Option<u32>, pub removed: Option<u32>, pub arguments: String }
pub struct Facts { pub exit_code: Option<i32>, pub timed_out: bool, pub tests_total: Option<u32>, pub tests_failed: Option<u32>, pub results: Option<u32> }
pub fn from_stored(kind: EventKind, payload: &Value) -> UiEvent;
pub struct LiveMapper;   // one per run; holds an AnswerStream per call index and skips a summary call's deltas
impl LiveMapper { pub fn map(&mut self, e: &RunEvent) -> Option<UiEnvelope>; }
```

- `label` and `detail` are the row's plain words:

| Tool | label | detail |
|---|---|---|
| `read_file`, `read_symbol` | Read | path |
| `write_file` | Wrote | path |
| `edit_file` | Edited | path |
| `list_dir` | Listed | path |
| `glob`, `grep`, `find_symbol` | Searched | pattern |
| `shell` | Ran | command |
| `run_tests` | Ran tests | path |
| `web_search` | Searched the web | query |
| `web_fetch` | Fetched | url |
| `finish` | Finish | (empty) |
| anything else | the tool's name | (empty) |

- `added` and `removed` are changed line counts from `edit_file`'s old and new strings, after dropping the lines both share at the start and end.
- `preview` and `arguments` are at most 4,000 characters, cut on a character boundary; `chars` is the full length.
- `covers` is what Always allow would cover: the tool's name, or for `shell` the command's first words from `lm_core::permissions::shell_words`, joined by ", ". `None` means only this exact command.

- [ ] **Step 1: Failing tests.** One per stored kind, with a payload copied from a real `events.db`. Also: `a_model_request_never_carries_messages` (a 1 MB history maps to under 200 bytes); `a_malformed_payload_maps_without_panicking`; `the_finish_call_streams_as_answer_deltas`; `a_summary_calls_deltas_are_dropped`; `edit_counts` (one changed line gives +1 −1).
- [ ] **Step 2: Implement the mapper.** Missing or mistyped fields become empty values, never a panic.
- [ ] **Step 3: Generate the bindings** with ts-rs into `ui/src/bindings`, and commit them.
- [ ] **Step 4: `record`** turns an `events.db` into a JSON array of envelopes. Record three fixtures from bench goals g1, g3 and g5 (our own fixture files, no web content): one clean, one with a guard refusal, one with a failed tool. Write `approval.json`, `blocked.json`, `model_error.json` and `stream.json` (live deltas with an answer stream and a restart) by hand from the types.
- [ ] **Step 5:** `cargo test` passes. Commit `app: typed run events and recorded fixtures`.

---

### Task 4: Running conversations

**Files:** Create `app/src-tauri/src/{sessions,pump,approvals}.rs`. Test: `app/src-tauri/tests/{sessions,approvals,recovery}.rs`, `app/src-tauri/tests/common/mod.rs`

**Interfaces:**
- Consumes: `lm_core::setup`, `LiveMapper`, `from_stored`.
- Produces:

```rust
pub trait Sink: Send + Sync + 'static { fn send(&self, batch: Vec<UiEnvelope>) -> bool; }   // false: the view is gone
pub struct Sessions;                        // Clone; holds one Store and the active runs
pub struct StartArgs { pub conversation: Option<String>, pub workspace: PathBuf, pub goal: String, pub model: String,
                       pub turn_budget: Option<u32>, pub mode: PermissionMode }
pub struct Started { pub conversation: String, pub session: String, pub turn: u32 }
impl Sessions {
    pub fn open(store: &Path) -> Result<Sessions, AppError>;
    pub async fn start(&self, config_dir: &Path, a: StartArgs, sink: Arc<dyn Sink>) -> Result<Started, AppError>;
    pub fn stop(&self, conversation: &str) -> bool;
    pub async fn answer(&self, conversation: &str, call_id: &str, a: ApprovalAnswer) -> Result<(), AppError>;
    pub fn attach(&self, conversation: &str, sink: Arc<dyn Sink>) -> Result<(), AppError>;
    pub fn running(&self) -> Vec<String>;
    pub fn view(&self, conversation: &str) -> Result<ConversationView, AppError>;
    pub fn list(&self) -> Result<Vec<ConversationInfo>, AppError>;      // newest updated_at first
    pub fn rename(&self, conversation: &str, title: &str) -> Result<(), AppError>;
    pub fn delete(&self, conversation: &str) -> Result<(), AppError>;
    pub async fn stop_all(&self, wait: Duration) -> usize;              // runs still unsaved after `wait`
}
pub struct ConversationInfo { pub id: String, pub title: String, pub workspace: String, pub workspace_exists: bool, pub model: String, pub updated_at: f64, pub turns: u32 }
pub struct ConversationView { pub info: ConversationInfo, pub events: Vec<UiEnvelope>, pub blocked_reason: Option<String> }
```

How it works:
- **Start** builds the agent with `setup`, subscribes, spawns `run_turn`, and returns once the first stored event names the conversation. A second start on a running conversation is an error.
- **The pump** sends batches at most every 16 ms. On `Lagged` it re-reads the session from the store after the last seq it sent. **Attach** is the same pump starting from seq 0, so a reloaded view gets the whole turn again. It subscribes before it reads the store, and drops any seq it has already sent.
- **`RunClosed { saved }`** goes out after `run_turn` returns. Only then is the conversation's row up to date.
- **The approver** holds one waiting answer per call id. `answer` waits up to 1 s for the question to open, because the event is published just before the loop asks.

- [ ] **Step 1: Test support.** A wiremock server speaks the OpenAI stream with scripted replies; a temp config points at it; a `Sink` collects envelopes.
- [ ] **Step 2: Failing tests, `sessions.rs`.**
  - `a_goal_runs_and_reopens_the_same`: after the run, `view().events` equals the live envelopes minus the live-only kinds, ignoring `at`.
  - `a_second_message_continues_the_history`: the second request's messages include the first turn.
  - `an_edited_config_applies_to_the_next_message`.
  - `stop_ends_the_run_as_cancelled`, with the model server holding its reply.
  - `two_conversations_run_at_once`; `a_second_start_on_a_running_conversation_is_refused`.
  - `a_turn_moved_on_elsewhere_closes_unsaved`.
  - `a_missing_workspace_still_opens_but_will_not_start`, and the error names the folder.
  - `a_conversation_without_history_cannot_continue`: `blocked_reason` says why.
  - `delete_while_running_is_refused`.
- [ ] **Step 3: Failing tests, `approvals.rs`.** Allow once runs the command; reject tells the model; always covers the next `cargo` call in the conversation and after reopening; stop while waiting ends the run; an answer to a closed question is an error.
- [ ] **Step 4: Failing tests, `recovery.rs`.** With a stream capacity of 4, a slow sink still receives every stored event once and in order. `attach_mid_approval_shows_the_question_again`. A sink that returns false is dropped, and the run finishes.
- [ ] **Step 5: Implement; tests pass.** Run the three files 20 times in a row with no failure. Commit `app: conversations, approvals and recovery`.

---

### Task 5: Commands, settings and start-up

**Files:** Create `app/src-tauri/src/{commands,models,settings,files,env_path}.rs`; modify `lib.rs` and `main.rs`. Test: inside each file

**Interfaces (Produces),** the commands, each returning `Result<_, String>`:

| Command | Arguments | Returns |
|---|---|---|
| `bootstrap` | | `Bootstrap { settings, config, conversations, running, mac, replay }` |
| `save_settings` | `Settings` | `Bootstrap` |
| `check_model` | `name` | `ModelCheck { answers, detail }` |
| `send_message` | `StartArgs`, channel | `Started` |
| `attach_run` | `conversation`, channel | |
| `open_conversation` | `conversation` | `ConversationView` |
| `stop_run` | `conversation` | `bool` |
| `answer_approval` | `conversation`, `call_id`, `answer` | |
| `list_conversations`, `rename_conversation`, `delete_conversation` | | |
| `search_files` | `workspace`, `query` | at most 20 relative paths |
| `open_link`, `reveal_folder` | `url` / `path` | |

```rust
pub struct Settings { pub config_dir: Option<PathBuf>, pub workspace: Option<PathBuf>, pub model: Option<String>,
                      pub turn_budget: Option<u32>, pub mode: Option<String>, pub theme: String }
pub enum ConfigState { Missing { path: String }, Invalid { message: String }, Ready { dir: String, models: Vec<ModelInfo>, default_model: String, default_mode: String } }
pub struct ModelInfo { pub name: String, pub provider: String, pub context_window: u32, pub turn_budget: u32, pub can_set_budget: bool }
```

- [ ] **Step 1: Config and settings.** The config folder is `$LABMATE_CONFIG`, else the setting, else `~/.labmate/config`. `Missing` means it has no `harness.toml`; `Invalid` carries the loader's message. Settings live in the app's config folder. A corrupt file is renamed `settings.json.bad` and defaults are used. Tests for each, including `the_config_folder_is_never_written`.
- [ ] **Step 2: Model check.** For `openai`, a GET on `<base_url>/models` with a 2 s limit: any HTTP reply counts as answering. For `claude_cli`, the command is on PATH. `detail` is one plain sentence. `can_set_budget` is true only for `openai`.
- [ ] **Step 3: PATH.** On macOS, when `TERM` is unset (a Finder launch), run `$SHELL -ilc` to print PATH between two markers, with a 3 s limit, and merge it in front of the current one. This happens in `main` before any thread starts. On failure, keep the current PATH. Tests: markers are parsed out of a noisy shell start-up; a hanging shell times out; an empty result changes nothing.
- [ ] **Step 4: File search.** Walk the workspace with the `ignore` crate (respects `.gitignore`, at most 20,000 files). Match the query's letters in order, ignoring case, and rank file-name matches, then shorter paths, first. Tests for ranking and for a query with no match.
- [ ] **Step 5: Links.** `open_link` accepts only `http` and `https`, and refuses `file:`, `javascript:` and anything else. The webview can't open links any other way.
- [ ] **Step 6: Quitting.** With runs active, closing or ⌘Q asks "A run is going. Stop it and quit?" On yes, `stop_all` with a 5 s limit, then exit.
- [ ] **Step 7:** Register everything; `check.sh` passes. Commit `app: commands, settings, PATH and quitting`.

---

### Task 6: View state and replay

**Files:** Create `app/ui/src/state/{reducer,store,batcher}.ts`, `app/ui/src/api/{types,tauri,replay}.ts`. Test beside each

**Interfaces (Produces):**

```ts
type Step =
  | { kind: 'think'; text: string; ms?: number; live: boolean }
  | { kind: 'text'; text: string; live: boolean }
  | { kind: 'tool'; id: string; call: CallView; state: 'drafting' | 'running' | 'ok' | 'error'; ms?: number; preview?: string; chars?: number; cut?: boolean; facts?: Facts }
  | { kind: 'guard'; guard: string; action: string; message: string; draft?: string }
  | { kind: 'note'; text: string };                                        // compaction, budget
interface Turn { session: string; turn: number; startedAt: number; goal: string; model: string; steps: Step[]; answer: string; answering: boolean; end?: End; saved?: boolean; lastCall?: { tokensPerSecond: number; promptTokens: number } }
interface Chat { id: string; turns: Turn[]; approval?: Approval; running: boolean; unread: boolean; queue: string[]; draft: string }
function apply(chat: Chat, events: UiEnvelope[]): Chat;                    // pure
interface Api { /* one method per command in Task 5 */ }
```

Rules the reducer keeps:
- `turn_started` creates its turn, or **resets** it if it exists. That is what makes attach work.
- `model_reply` **replaces** everything streamed for the current call. After each reply the state depends only on stored events.
- `restarted` drops the current call's streamed steps and answer.
- A guard refusal after a `finish` call moves the streamed answer into that guard row's `draft` and clears `answer`.
- `ended` sets `answer`. If the last text step says the same thing, that step is removed, so the answer never shows twice.
- The approval card exists only while the chat is running.

- [ ] **Step 1: Failing tests.** For every fixture: `live_equals_reopened` (applying the full stream equals applying only its stored events); `batching_does_not_matter` (one event at a time equals all at once); `a_turn_replayed_twice_is_the_same`. Then one test for each rule above, and `an_unknown_event_type_is_ignored`.
- [ ] **Step 2: Implement the reducer.** Finished turns keep their object identity, so React can skip them.
- [ ] **Step 3: The store** holds all chats, exposes `useChat(id)` and `useChatList()` through `useSyncExternalStore`, and applies batches at most once per frame. When a run closes in a chat that isn't open, it sets `unread`.
- [ ] **Step 4: `replay.ts`** implements `Api` from the fixtures, at a chosen tokens-per-second rate, in a plain browser: `npm run dev` then `?replay=stream&rate=100`. Setting `LABMATE_REPLAY="stream&rate=100&history=30"` does the same inside the Tauri window, through `Bootstrap.replay`.
- [ ] **Step 5:** Tests pass. Commit `app: chat state and replay`.

---

### Task 7: The chat column

**Files:** Create `app/ui/src/chat/{ChatView,TurnView,ThinkRow,ToolRow,GuardRow,TextBlock,Answer,EndLine,RunningLine,Markdown,CodeBlock}.tsx` with CSS Modules, and `chat/{scroll,blocks,highlight,format}.ts`. Test beside each

**Interfaces:** Consumes `Chat` and `Turn` from Task 6. Produces `ChatView({ chat })`.

- [ ] **Step 1: Failing component tests,** one for each row kind and state, from fixtures. Exact strings:
  - `Done in 41s · 5 tool calls · 1 guard refusal · 18.2k tokens`; `1 tool call`; no guard part at zero; minutes as `2m 5s`.
  - `Blocked`, `Stopped` and `Model error`, each followed by the harness's own text.
  - `No end recorded` for a turn that isn't running and has no end.
  - `Ran tests` with `4 passed`, or `2 of 6 failed`. `Edited` with `+1 −1`.
  - A refused finish reads `Finish sent back by the verification guard`, with the message as an amber note and the draft folded under it.
- [ ] **Step 2: Rows.** Think is one line with a live excerpt, its time, and the full text on click. Tool rows unfold to their arguments and the preview, with `Cut: showing 4,000 of 182,400 characters` when cut. Text between tools is plain secondary-colour markdown. The running line shimmers with the elapsed time, and reads `Writing the answer` while answer text streams.
- [ ] **Step 3: Markdown.** GitHub-flavoured, with maths (`trust: false`) and code blocks that have a language label and Copy. Only the last block re-renders while streaming. Shiki uses its JavaScript regex engine, because the CSP blocks WebAssembly. Highlight the ten languages the jobs need: python, rust, typescript, javascript, bash, json, toml, yaml, latex, csharp.
- [ ] **Step 4: Untrusted content tests.** `raw_html_is_shown_as_text`; `images_are_never_loaded` (an image becomes a link with its alt text); `a_link_calls_open_link_on_click_only`; `a_javascript_link_is_plain_text`; each link's title shows its real address.
- [ ] **Step 5: Scrolling.** Follow the bottom until the reader scrolls up, as in the spike. Finished turns get `content-visibility: auto` with `contain-intrinsic-size: auto 600px`. Tests: opening a long chat lands at the bottom; unfolding a row doesn't jump.
- [ ] **Step 6:** Screenshots of the `stream`, `approval` and `blocked` fixtures in both themes, next to the mockup. Commit `app: the chat column`.

---

### Task 8: The input box

**Files:** Create `app/ui/src/composer/{Composer,ModelPill,ModePill,PlusMenu,FilePicker,ApprovalCard,Meters,QueueList,Banner}.tsx`, `composer/keys.ts`. Test beside each

**Interfaces:** Produces `Composer({ chat })`, which draws the approval card instead while `chat.approval` is set.

- [ ] **Step 1: Failing tests for keys.** Enter sends; Shift+Enter adds a line; **Enter while an input method is composing does neither**; Esc twice within 600 ms stops; ↑ in an empty box recalls the last message; an empty or blank message never sends.
- [ ] **Step 2: The card.** It grows to 14 lines, then scrolls. Left: **+** (Mention a file, Choose workspace) and the permission pill. Right: the model pill, and Send, which becomes Stop during a run. The workspace can change only before the first message.
- [ ] **Step 3: The model pill** lists the models with a dot for "answers", checked when the menu opens and when the window gets focus. Thinking is 0, 128, 512 or Default, shown only when `can_set_budget`. The choice is remembered.
- [ ] **Step 4: The queue.** During a run, Send adds to a visible, removable list. The next message goes only after `done`. Any other ending puts the queued text back in the box, above what is already typed. Tests for all four endings.
- [ ] **Step 5: Sending checks the model first.** When it doesn't answer, the banner gives the detail and a Retry, and the text stays in the box. Test: no `send_message` call was made.
- [ ] **Step 6: The approval card** shows the tool, the exact command (wrapped, never shortened) and the folder, with Reject, Allow once and Always allow. The last one says what it covers: "any `cargo` command in this chat", or "this exact command" when `covers` is empty. Nothing is focused by default, so a stray Enter can't approve.
- [ ] **Step 7: Under the card:** tokens per second for the last call, and how full the context is (prompt tokens over the model's window).
- [ ] **Step 8:** Tests pass. Commit `app: the input box`.

---

### Task 9: Sidebar, header and first launch

**Files:** Create `app/ui/src/sidebar/{Sidebar,ChatGroup,ChatItem,Search,ThemeSwitch}.tsx`, `app/ui/src/shell/{Header,SetupScreen,EmptyChat,ErrorBoundary}.tsx`; modify `App.tsx`. Test beside each

- [ ] **Step 1: The sidebar.** Mark and name, New chat (⌘N), Search by title, then chats grouped by workspace folder: newest first, 5 per group and "Show more", with an unread dot and a running spinner. Order comes from `updated_at`, never from arrival. Two folders with the same name show their parent too. It drags from 264 to 420 px, collapses to a rail, and becomes a drawer under 768 px.
- [ ] **Step 2: The header.** `workspace / title`, and a menu with Rename, Delete (asks first) and Show in Finder. No Trace tab yet.
- [ ] **Step 3: The setup screen** shows for `Missing` and `Invalid`: what was looked for and where, and Choose config folder. An invalid config shows the loader's message and Try again.
- [ ] **Step 4: An empty chat** has the mark, one line, a workspace chip and the input box in the centre. The starter chips wait for U3.
- [ ] **Step 5: What can go wrong, in words.** Tests for each: an unsaved turn reads "This turn wasn't saved: the conversation was continued somewhere else"; a missing workspace names the folder and keeps the box off; a chat without history says it can be read but not continued, with "New chat in this folder".
- [ ] **Step 6: Switching chats** keeps each chat's typed draft, scroll position and queue. Test: events for chat A never change chat B.
- [ ] **Step 7: Reload.** On start, the view reopens and attaches to every running conversation.
- [ ] **Step 8:** `check.sh` passes. Commit `app: sidebar, header and first launch`.

---

### Task 10: Put together and measured

**Files:** Create `app/ui/src/measure/frameMeter.ts`, `harness/docs/decisions/017-the-app.md`, `docs/superpowers/results/<run date>-labmate-ui-u1.md`; complete `app/README.md`; link the app from `harness/README.md`

- [ ] **Step 1: A real run, no pod.** On the release build opened from Finder, with `claude-code-haiku`: fix a bug in a scratch folder, approve `run_tests`, stop a second run midway, quit, reopen and continue. Record what was seen at each step, with screenshots.
- [ ] **Step 2: Speed.** In the release build's window, replay 100 tokens/s with 30 finished turns above. U0's gate: p95 frame at most 20 ms, none over 100 ms, at most 3 over 50 ms. Three valid runs.
- [ ] **Step 3: Compare with the CLI.** The same goal, model and config through `labmate run --permission full-access` and through the app in Full access send identical first request bodies and store the same `config_hash`.
- [ ] **Step 4: Documents.** Decision 017 records calls A-K with both views and what the harnesses we studied do. The README says how to build, run, choose a config and replay.
- [ ] **Step 5:** Opus whole-branch review, one fix wave, `check.sh` and the harness suites green. Commit `docs: the app, decision 017 and U1 results`.

---

### Task 11: On the pod model (needs Zach's go)

The spec's done line: "a real goal runs from the app against the pod model, and can be stopped, approved and reopened after a restart."

- [ ] **Step 1: Quote and ask.** About 1 hour on an RTX A6000 ($0.69/h on 2026-12-07) or an L40 ($0.82/h), with a 1.5 h hard stop. Re-check the price and stock first.
- [ ] **Step 2: With Qwen,** run one bug fix with approvals and one research question. Confirm that the answer streams during the `finish` call. If llama.cpp sends the arguments in one piece, record it: the answer then appears at once, after `Writing the answer`.
- [ ] **Step 3: Zach tries it** on his Mac and says whether it feels right. Then delete the pod and record the results.

## Out of scope

Trace tab and Runs (U2). Right panel, Settings, starter chips and the `.dmg` (U3). Windows (W). Jobs (with S4). Opening a benchmark store read-only, which U2 needs and U1 doesn't.
