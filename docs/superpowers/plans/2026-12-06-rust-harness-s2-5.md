# Labmate Rust harness, step S2.5: implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add the three harness seams the Labmate app needs: a live event stream, saved conversations, and permission modes with approvals. `labmate run` and the benchmark must behave exactly as they do at S3. The plan stops before the S2.5 pod run.

**Architecture:**
- **Store:** `lm-store` moves to schema version 1 (`PRAGMA user_version`).
  - A new `conversations` table holds each conversation's title, workspace, model, turn count and message history (JSON).
  - Sessions gain `conversation_id` and `turn`.
  - Opening an older store migrates it in one transaction. Old sessions become one-turn conversations with no saved history.
- **Conversations:** `lm-core` gains `Conversation`: the history, the turn count, the permission mode and the always-allow list.
  - `Agent::run_turn` replaces `run_in`.
  - At the end of every turn, whatever its status, the agent writes the history to the store.
  - `Agent::resume` reads it back.
- **Event stream:** `Agent::subscribe` returns a `tokio::sync::broadcast` receiver.
  - `Log::event` publishes each event right after writing it, with its seq.
  - `Caller::call` publishes the model's live deltas.
  - Sending never waits. A receiver that falls behind gets `Lagged`, and can re-read the stored events from the store by seq.
- **Permissions:** a new `lm-core` module, `permissions.rs`, holds the mode table, the `Approver` trait and the always-allow list.
  - `run_call` checks the mode, then the existing guards, then asks.
  - A run clock leaves approval waits out of the deadline.
- **CLI:**
  - `--permission`, and `permission_mode` in `harness.toml`;
  - `labmate chat --resume <id>` and `labmate conversations`;
  - a y / n / a prompt on the terminal.

**Tech Stack:** Rust 1.99 stable and the existing workspace crates. No new dependencies; `lm-core` turns on tokio's `sync` feature.

**Spec:** `docs/superpowers/specs/2026-12-05-labmate-ui-design.md`: the section "Harness changes first: step S2.5", plus its "Testing" and "Left to the builder" sections. Two amendments, pending Zach's approval with this plan:
1. **The no-regression baseline is S3, not S2.** S3 changed the harness, so comparing S2.5 against S2 would mix S3's effects into S2.5's.
   - The baseline is Qwen at 7a46574: arm `s3-qwen-on-2026-12-06` for g1 and g3-g5 (all 5/5), and `s3-qwen-g2b-on-2026-12-06` for g2 (1/5, on the second search regime).
   - The rule is the harness design's: no goal drops by 2 or more passes out of 5.
2. **A test resumes a conversation after S3 compaction** (trim and summary). It checks that the model gets the compacted history, not the original.

**Calls this plan makes.** The spec leaves these to the builder. Each is listed for Zach to check. Two files back them:
- what DeepSeek, prime-agent and Claude Code do: `s2-5-grounding.md`;
- an independent view: `s2-5-independent-view.md`.

Both are in `/Users/zachstallbohm/Library/Application Support/Claude/side-session-notes/local_f088589f-d824-46a2-b030-b6bde6d223e4/`, outside the repo. Task 6's decision entry carries their substance into the repo.
- **A. Stream:** a broadcast channel of 4,096 events.
  - A subscriber that falls behind loses events; the loop never waits for it. It re-reads stored events from the store by seq.
  - An approval request is stored before the loop waits on it, so a subscriber catching up still finds it.
  - Lost deltas are replaced by the stored `model_response`.
- **B. History:**
  - The full message history is saved after every turn, as `{"format": 1, "messages": [...]}`, in the same transaction that finishes the turn's session. This covers blocked, cancelled and failed turns too.
  - After a crash mid-turn, resume starts from the last finished turn and marks the orphaned session `interrupted`.
  - If another process continued the conversation meanwhile, the save is skipped with a warning instead of overwriting the newer turn.
- **C. Old sessions:**
  - Before migrating, the store is copied to `<file>.schema0.bak`.
  - Each old session becomes a one-turn conversation whose id is the session id. It can be listed and traced, but not continued: there is no saved history, and rebuilding one from events would not be exact.
  - Sessions an older labmate writes later are picked up the same way on the next open.
- **D. Shell and "Always allow":** the rule covers a command line only if every command in it starts with an allowed first word. The line is split outside quotes on `;`, `&&`, `||`, `|`, `&` and newlines.
  - Some lines can't be checked this way:
    - lines with `$(`, backticks, `<(`, `>(`, or a `<` or `>` other than `2>&1`;
    - lines with a command that starts with `NAME=value`;
    - lines with a command whose first word is a launcher: `sh`, `bash`, `zsh`, `dash`, `fish`, `env`, `sudo`, `doas`, `xargs`, `eval`, `exec`, `command`, `nohup`, `nice`, `time`, `timeout` or `watch`.
  - For those lines, "Always" allows that exact line again, nothing more.
- **E. Unlisted tools:** a tool the spec's table doesn't name (a later MCP or embedder tool) is treated like `shell`: refused in Read only, asked in Workspace write.
- **F. Order of checks:** mode refusal, then the guards' before-call checks, then asking. The deadline's remaining time is computed after any wait.
  - A call a guard denies is never put to the user.
  - A `run_tests` call whose arguments are invalid isn't asked about either; it fails on its own, as today.
  - Refused and rejected calls go through loop detection like any failed call.
- **G. Resume:**
  - `--resume` takes a full id, a unique prefix, or `latest`.
  - The conversation keeps its workspace; a different `--workspace` is a usage error.
  - The model is `--model` if given, else the conversation's.
- **H. CLI surface:**
  - `labmate conversations` lists ids.
  - Rename and delete are store methods for the app, with no CLI commands.
  - `labmate chat` without a terminal, in Workspace write, warns up front that `shell` and `run_tests` will be refused.
- **I. Retries mid-stream:** the model client sends a `Restart` delta before each retry, so a live view can drop the failed attempt's text.

## Global Constraints

- **Location:** all code is under `harness/` in the `labmate-rs` worktree (`/Users/zachstallbohm/Work/Labmate/.claude/worktrees/labmate-rs`), on the `labmate-rs` branch.
  - It's built on S3's results commit, 71e1fbd, before any S4 work, and before decision 010's loop-guard fix (re-reads of trim-masked results). That fix changes runs, and S2.5 must not.
  - Nobody else commits to `labmate-rs` while it runs.
  - The old Python harness (`services/`, `eval/`, `infrastructure/`) is never modified.
- **`labmate run` and the benchmark don't change:**
  - `labmate run` defaults to Full access, which is exactly today's behaviour;
  - its stdout, stderr, `--json` keys and exit codes stay the same;
  - the bench's commands and configs stay the same, and so do the event kinds and payload fields it reads (`tool_call`, `tool_result`).
  - The session `config_hash` changes once, because `HarnessConfig` gains a field. The decision entry says so.
- **The mode table, verbatim from the spec:**

| Mode | Reads, search, web | `write_file`, `edit_file` | `shell`, `run_tests` |
|---|---|---|---|
| Read only | allowed | refused | refused |
| Workspace write | allowed | allowed | ask |
| Full access | allowed | allowed | allowed |

- **Mode names:** `read-only`, `workspace-write`, `full-access` (in `harness.toml`, on `--permission`, in stored events).
- **Defaults:** `labmate run` and the benchmark use Full access. `labmate chat` (and later the app) use Workspace write. `--permission` beats `permission_mode` in `harness.toml`, which beats the command's default.
- **File tools stay confined to the workspace in every mode.** `lm-tools`' path checks don't change.
- **Asking:**
  - Reject, Allow once, or Always allow.
  - "Always allow" lasts for the conversation, survives a restart, and covers the tool. For `shell` it covers first words (call D).
  - The deadline pauses while a request waits.
  - Where nothing can answer (`labmate run`, `--json`, no terminal), an ask becomes a refusal with a clear message.
- **What is stored:**
  - Text and reasoning deltas are not stored.
  - Approval requests and answers are a new event kind, `approval`.
  - The `goal` payload gains `permission_mode`, and the `end` payload's stats gain `approval_wait_s`. Everything else is stored exactly as today.
- **Readers skip event kinds they don't know,** with a one-line note.
- **Titles:** the first goal, shortened by `title_from_goal` (Task 1). No model call.
- **Model-neutral:** nothing here calls the model outside the loop's own turns and S3's summary call.
- **No Claude API:** no Anthropic API key and no per-token billing anywhere.
- **Read-only material:**
  - Never run anything from `~/Work/prime-agent` or `~/Work/deepseek-harness`, and copy no code from them.
  - Never run any git command in `~/Work/optcg-ai`.
- **Commits:**
  - Stage by exact path.
  - `git -c user.email=7896387+Satokaheni@users.noreply.github.com commit`.
  - The message ends with a blank line and a `Co-Authored-By:` line naming the model that wrote the commit.
  - Never push. Never `git stash`. Never `git add -f`. Never commit `.superpowers/`.
- **Checks before each commit** (from `harness/`):
  - `cargo fmt --all -- --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace`
  - `pre-commit run --files <changed files>`
- **Spend:** nothing in this plan rents a pod.

## Review Focus

1. **A compound shell line under "Always allow".** After "Always" on `echo a`, the line `echo b && rm -rf x` must still ask. Test: Task 4 `compound_lines_ask_unless_every_command_is_allowed`.
2. **Two processes opening an old store at once** (the app and the CLI). The migration must run once, and both opens must succeed. Test: Task 1 `migration_runs_once_when_two_opens_race`.
3. **Cancel while an approval is pending.** The run must end `cancelled` promptly, the tool must not run, and the history must stay valid. Test: Task 4 `cancel_while_waiting_ends_the_run_without_running_the_tool`.
4. **Resume after a cancelled turn.** Every tool call in the saved history must have its result, so the next request isn't rejected. Test: Task 2 `resume_after_a_cancelled_turn_has_every_tool_call_answered`.
5. **Two writers on one conversation** (the app and `labmate chat --resume`). The second turn to finish must not overwrite the first's saved history. Its session is still finished and traceable, and it warns. Test: Task 2 `a_second_writer_does_not_overwrite_a_newer_turn`.

---

### Task 1: Store schema 1: conversations, migration, unknown kinds

**Files:**
- Modify: `harness/crates/lm-store/src/lib.rs`, `harness/crates/lm-store/src/schema.sql`
- Create: `harness/crates/lm-store/src/conversations.rs`, `harness/crates/lm-store/src/migrate.rs`
- Modify: `harness/crates/lm-cli/src/trace.rs`; `harness/crates/lm-core/src/agent.rs` (the one `new_session` call); `harness/crates/lm-core/tests/agent.rs` and any other caller of `timeline` (it now returns `Timeline`)
- Test: `harness/crates/lm-store/tests/conversations.rs`, `harness/crates/lm-store/tests/migrate.rs`, `harness/crates/lm-store/tests/store.rs`, `harness/crates/lm-cli/tests/cli.rs`

**Interfaces:**
- Produces (in `lm-store`):
  - `pub const SCHEMA_VERSION: u32 = 1;`
  - `pub struct ConversationId(pub String)`, with the same derives and id generator as `SessionId`.
  - `pub struct ConversationRow { pub id: ConversationId, pub title: String, pub workspace: String, pub model: String, pub created_at: f64, pub updated_at: f64, pub turns: u32 }`
  - `pub fn title_from_goal(goal: &str) -> String`
  - `Store::schema_version(&self) -> Result<u32, StoreError>`
  - `Store::new_conversation(&self, title: &str, workspace: &str, model: &str) -> Result<ConversationId, StoreError>`
  - `Store::new_session(&self, conv: &ConversationId, turn: u32, goal: &str, model: &str, config_hash: &str) -> Result<SessionId, StoreError>` (replaces the old signature)
  - `Store::finish_turn(&self, s: &SessionId, status: &str, conv: &ConversationId, prev_turns: u32, model: &str, history: &str) -> Result<bool, StoreError>`. In one transaction it:
    - finishes the session, as `finish` does;
    - sets the conversation's history, `turns = prev_turns + 1`, model and `updated_at = now`, but only `WHERE turns = prev_turns`.
    - It returns false when that update matched no row, because another writer moved the conversation on.
  - `Store::resolve_conversation(&self, key: &str) -> Result<Vec<ConversationId>, StoreError>`:
    - `latest` gives the newest conversation;
    - an exact id gives that id;
    - otherwise it gives up to two ids starting with `key`.
  - `Store::mark_interrupted(&self, conv: &ConversationId, after_turn: u32) -> Result<(), StoreError>`: sets status `interrupted` on the conversation's sessions that are still `running` with `turn > after_turn`.
  - `Store::conversation(&self, id: &ConversationId) -> Result<Option<(ConversationRow, Option<String>)>, StoreError>` (the second item is the history JSON; `None` for a migrated session)
  - `Store::conversations(&self) -> Result<Vec<ConversationRow>, StoreError>` (newest `updated_at` first, then id descending)
  - `Store::conversation_sessions(&self, id: &ConversationId) -> Result<Vec<(SessionId, u32)>, StoreError>` (by turn)
  - `Store::conversation_events(&self, id: &ConversationId, kind: EventKind) -> Result<Vec<EventRow>, StoreError>` (by turn, then seq)
  - `Store::rename_conversation(&self, id: &ConversationId, title: &str) -> Result<bool, StoreError>` and `Store::delete_conversation(&self, id: &ConversationId) -> Result<bool, StoreError>` (false when there is no such id; delete removes its sessions and events in the same transaction)
  - `Store::timeline(&self, s: &SessionId) -> Result<Timeline, StoreError>`, with `pub struct Timeline { pub events: Vec<EventRow>, pub skipped: Vec<SkippedEvent> }` and `pub struct SkippedEvent { pub seq: i64, pub kind: String }`
  - `EventKind::Approval`, stored as `"approval"`
  - `StoreError::NewerSchema { found: u32, known: u32 }`, displayed as `store schema {found} is newer than this labmate understands ({known}); use a newer labmate`

- [ ] **Step 1: Write the failing tests**

`tests/conversations.rs`:
```rust
#[test]
fn title_from_goal_shortens_on_a_word_boundary() {
    assert_eq!(title_from_goal("Fix the failing test in parser.rs"), "Fix the failing test in parser.rs");
    assert_eq!(title_from_goal("  \n  Summarise   the\tlogs  \nsecond line"), "Summarise the logs");
    assert_eq!(
        title_from_goal("Add a retry with exponential backoff to every HTTP call the fetcher makes, then rerun the suite"),
        "Add a retry with exponential backoff to every HTTP call the…"
    );
    assert_eq!(
        title_from_goal("Réparer le test qui échoue dans le module d’analyse syntaxique, puis relancer la suite"),
        "Réparer le test qui échoue dans le module d’analyse…"
    );
    assert_eq!(title_from_goal(&"a".repeat(80)), format!("{}…", "a".repeat(59)));
    assert_eq!(title_from_goal("   \n\t "), "Untitled");
}
```
The rule these pin:
- Take the first line with any non-whitespace, collapse whitespace runs to one space, and trim it.
- If it is at most 60 characters, that is the title.
- Otherwise, look at the first 60 characters. Cut at the last space among them if that space is at index 30 or later; else keep the first 59 characters. Trim the end and append `…`.
- An empty goal is `Untitled`.

Also in `tests/conversations.rs`:
- `finish_turn_records_history_and_turns`: a new conversation and two sessions (turns 1 and 2).
  - `finish_turn(&s1, "done", &c, 0, "qwen", "a")` and `finish_turn(&s2, "blocked", &c, 1, "qwen", "b")` both return true.
  - `conversation(&c)` gives `turns == 2`, `model == "qwen"`, history `Some("b")` and `updated_at >= created_at`.
  - `conversation_sessions(&c)` gives the two session ids with turns `[1, 2]`, and the sessions' statuses are `done` and `blocked`.
- `finish_turn_with_a_stale_turn_count_keeps_the_newer_history`:
  - After the two calls above, `finish_turn(&s3, "done", &c, 1, "qwen", "stale")` returns false.
  - The history is still `"b"`, `turns` is still 2, and `s3` is finished with status `done`.
- `resolve_conversation_by_id_prefix_and_latest`:
  - an exact id gives `[id]`;
  - a unique 12-character prefix gives `[id]`;
  - the empty prefix gives two ids;
  - `latest` gives the newest;
  - an unknown key gives `[]`.
- `mark_interrupted_only_touches_running_sessions_after_the_turn`: sessions at turn 1 (`done`), turn 2 (`running`) and turn 3 (`running`). `mark_interrupted(&c, 2)` changes only turn 3.
- `conversations_list_newest_first`: three conversations, saved in the order b, c, a. The list is `[a, c, b]`.
- `rename_and_delete`: rename returns true and changes the title. Delete returns true; afterwards `conversation` is `None`, and the deleted session's timeline has no events. Both return false for an unknown id.
- `conversation_events_filters_by_kind_across_turns`: two sessions with `goal` and `tool_call` events. `conversation_events(&c, EventKind::Goal)` returns the two goal rows in turn order.
- `timeline_skips_unknown_kinds`: append a `goal` event, then insert a row of kind `"jobs"` through a second `rusqlite::Connection`. `timeline` returns the goal in `events`, and `skipped == [SkippedEvent { seq: 2, kind: "jobs".into() }]`.

`tests/migrate.rs` (builds schema-0 files with the S3 `schema.sql` text, copied into the test as a constant):
- `fresh_store_is_schema_1`: `schema_version() == 1`.
- `schema_0_sessions_become_one_turn_conversations`: a schema-0 file with two sessions, each with a `goal` event whose payload has a `workspace`. After `Store::open`:
  - `schema_version() == 1`;
  - `conversations()` has two rows, whose ids equal the session ids;
  - each row's title is `title_from_goal(goal)`, its workspace comes from the goal payload, and `turns == 1`;
  - `conversation(id)`'s history is `None`;
  - each session's timeline is unchanged.
- `schema_0_session_without_a_goal_event_gets_an_empty_workspace`.
- `migrating_a_schema_0_store_leaves_a_backup`: `<file>.schema0.bak` exists afterwards. Opened with plain `rusqlite`, it has `user_version` 0 and the same session count. A fresh store makes no backup.
- `sessions_written_by_an_older_labmate_are_picked_up`: on a schema-1 file, insert a session row with no `conversation_id`, as an S3 binary would. The next `Store::open` gives it a one-turn conversation.
- `migration_runs_once_when_two_opens_race`: a schema-0 file with 3 sessions, and two threads calling `Store::open` on it at once. Both succeed, and `conversations().len() == 3`.
- `newer_schema_is_refused`: set `PRAGMA user_version = 2` on a file. `Store::open` fails with `NewerSchema { found: 2, known: 1 }`.

`lm-cli/tests/cli.rs`:
- `trace_notes_skipped_unknown_kinds`: a stored session plus a raw `"jobs"` row. `labmate trace <id>` exits 0, and its stdout ends with `note: skipped 1 event of a kind this labmate doesn't know (jobs)`. The plural is `note: skipped {n} events of kinds this labmate doesn't know ({kinds})`, with the kinds sorted, deduplicated and joined by `, `.

- [ ] **Step 2: Run the tests and see them fail.** Run: `cargo test -p lm-store -p lm-cli`. Expected: compile errors for the missing items.

- [ ] **Step 3: Implement**
  - `schema.sql` becomes schema 1:
    - `conversations (id TEXT PRIMARY KEY, title TEXT NOT NULL, workspace TEXT NOT NULL, model TEXT NOT NULL, created_at REAL NOT NULL, updated_at REAL NOT NULL, turns INTEGER NOT NULL DEFAULT 0, history TEXT)`;
    - `sessions` gains `conversation_id TEXT` and `turn INTEGER`, with an index on `(conversation_id, turn)`;
    - `events` is unchanged.
  - **`migrate.rs`:** `Store::open` reads `user_version`.
    - 0 with a `sessions` table:
      1. Back up first. If `<file>.schema0.bak` doesn't exist, `VACUUM INTO` it; an "already exists" error from a racing open is ignored.
      2. In an `IMMEDIATE` transaction, read `user_version` again. If it is still 0, add the columns and create `conversations`.
    - 0 with no tables: create schema 1.
    - Either way, set `user_version = 1` and commit.
    - Above 1: `NewerSchema`.
    - **The backfill** then runs on every open, in the same kind of transaction. It is a no-op when nothing needs it. It gives each session with a `NULL` `conversation_id` its own conversation:
      - id = session id, title from the goal;
      - workspace = `json_extract` of the session's seq-1 `goal` payload's `workspace`, else `''`;
      - `created_at = started_at`, `updated_at = COALESCE(ended_at, started_at)`, `turns = 1`, history `NULL`;
      - and the session gets `turn = 1`.
  - **Unknown kinds:** `timeline` puts a row whose kind doesn't parse into `skipped` rather than failing. A payload that isn't JSON is still an error.
  - **`trace.rs`:**
    - prints the skipped note after the timeline;
    - adds `approval` lines: `request {tool}: {command} (in {folder})` for `phase: "request"`, and `{answer} after {waited_ms / 1000:.1}s` for `phase: "answer"`.
  - **`agent.rs`, interim until Task 2:** `run_in` creates one conversation per call with `title_from_goal(goal)` and calls `new_session(&conv, 1, ...)`. Task 2 replaces this.

- [ ] **Step 4: Run the tests and see them pass.** Run: `cargo test --workspace`. Expected: all pass.

- [ ] **Step 5: Commit**: `store: schema 1 with conversations; migration; unknown kinds skipped`

---

### Task 2: Conversations in the agent: saved after every turn, resumed exactly

**Files:**
- Modify: `harness/crates/lm-model/src/types.rs` (`Deserialize` on `Message` and `ToolCall`)
- Create: `harness/crates/lm-core/src/conversation.rs`; modify `harness/crates/lm-core/src/lib.rs`, `harness/crates/lm-core/src/agent.rs`
- Modify: `harness/crates/lm-cli/src/run.rs`, `harness/crates/lm-cli/src/chat.rs` (call `run_turn`; no new CLI behaviour yet)
- Modify: `harness/crates/lm-core/tests/agent.rs`, `harness/crates/lm-core/tests/context.rs` (every `run_in` call becomes `run_turn`)
- Test: `harness/crates/lm-core/tests/conversation.rs`, `harness/crates/lm-model/tests/types.rs`

**Interfaces:**
- Consumes: Task 1's store methods and `title_from_goal`.
- Produces (in `lm-core`):
  - `pub struct Conversation { pub workspace: PathBuf, pub history: Vec<Message>, pub turns: u32, /* id: private */ }`, with `Conversation::new(workspace: PathBuf) -> Conversation` and `Conversation::id(&self) -> Option<&ConversationId>`.
  - `Agent::run_turn(&self, conv: &mut Conversation, goal: &str, cancel: CancellationToken) -> RunResult`.
  - `Agent::run(&self, goal: &str, ws: &Path, cancel: CancellationToken) -> RunResult` keeps its signature: a one-turn conversation.
  - `Agent::resume(&self, key: &str) -> Result<Conversation, ResumeError>`. `key` is anything `resolve_conversation` takes.
  - `pub enum ResumeError { NotFound(String), Ambiguous(String), NoHistory(String), Corrupt { id: String, error: String }, Store(StoreError) }`, displayed as:
    - `no conversation {key}`
    - `{key} matches more than one conversation; use more of the id`
    - `conversation {id} was recorded before conversations were saved; labmate trace {id} shows it, but it can't be continued`
    - `conversation {id} has a saved history this labmate cannot read: {error}`
  - The saved history is `{"format": 1, "messages": [...]}`. Any other format number is `Corrupt`.
  - `RunResult` gains `pub conversation: Option<ConversationId>`.
  - `run_in` is removed.

- [ ] **Step 1: Write the failing tests** (`tests/conversation.rs`, with the `FakeModel` and helpers in `tests/common`):
  - `run_makes_a_one_turn_conversation`: after `Agent::run`, `conversations()` has one row, with `turns == 1` and the title from the goal.
  - `each_turn_saves_the_history_the_next_turn_starts_from`: two `run_turn` calls on one `Conversation`. The stored history deserialises to exactly `conv.history`. `turns == 2`. `conversation_sessions` gives turns `[1, 2]`.
  - `resume_continues_with_the_same_history`: agent A runs two turns. Agent B, a new `Agent` on the same store file, calls `resume(id)`:
    - `resumed.history == conv.history`, `turns == 2`, and the workspace is the same;
    - B then runs turn 3, and its model's first request has `messages == conv.history` followed by `User { text: goal3 }`.
  - `resume_after_compaction_sends_the_compacted_history` (amendment 2): set up the context limits and `FakeModel::with_summary` the way `tests/context.rs` does, so turn 1 runs a trim and a summary. Then:
    - turn 1's `stats.compactions >= 1` and `stats.summaries >= 1`;
    - resume in a new agent: `resumed.history == conv.history`, and it contains the summary text;
    - in turn 2, no request message contains the trimmed tool output's original text.
  - `resume_after_a_cancelled_turn_has_every_tool_call_answered`: turn 1's model asks for two `shell` calls, and the token is cancelled during the first (a slow command, cancelled after 200 ms). After resume:
    - every assistant tool-call id in the history has a `ToolResult`;
    - turn 2 ends `Done`.
  - `a_second_writer_does_not_overwrite_a_newer_turn`: two `resume`s of one conversation, A and B. A runs a turn, then B runs a turn.
    - The stored history is A's, and `turns` is A's.
    - B's `RunResult` is unaffected, and B's session is finished with its own status.
  - `resume_marks_an_orphaned_session_interrupted`: a session of the conversation is left `running` at turn `turns + 1`, as a crash would leave it. After `resume`, its status is `interrupted`.
  - `resume_unknown_id_is_not_found`, `resume_ambiguous_prefix_is_refused`, `resume_migrated_session_has_no_history`, and `resume_unreadable_history_is_corrupt` (history set to `"{"`, and to `{"format": 2, "messages": []}`, through a raw connection).
  - `lm-model/tests/types.rs`: `messages_round_trip_through_json`, covering each `Message` variant (reasoning `None` and `Some`, empty and non-empty tool calls). `serde_json::from_str(&serde_json::to_string(&m)?)? == m`.

- [ ] **Step 2: Run the tests and see them fail.** Run: `cargo test -p lm-core --test conversation -p lm-model --test types`. Expected: compile errors.

- [ ] **Step 3: Implement**
  - **`run_turn`:** on a conversation's first turn, create its row (`title_from_goal(goal)`, `conv.workspace`, `self.model_name`). The session's turn is `conv.turns + 1`.
  - **The system prompt** takes `{workspace}` from `conv.workspace`.
  - **After the `end` event:** call `finish_turn` (in place of `finish`) with `prev_turns = conv.turns` and the history in format 1, then add 1 to `conv.turns`. Do this for every status.
    - If it returns false, warn on stderr: `warning: conversation {id} was continued elsewhere during this turn; this turn is in the store (labmate trace {session}) but not in the conversation's saved history`.
  - **A store failure** warns once on stderr (as `Log` does today) and leaves the run's result unchanged.
  - **`resume`:** resolves the key, reads the row and parses the history; the workspace is the row's. It then calls `mark_interrupted(id, turns)`.

- [ ] **Step 4: Run the tests and see them pass.** Run: `cargo test --workspace`. Expected: all pass.

- [ ] **Step 5: Commit**: `harness: conversations saved after every turn, and resume`

---

### Task 3: A live event stream from the loop

**Files:**
- Modify: `harness/crates/lm-model/src/types.rs` (`Delta::Restart`), `harness/crates/lm-model/src/openai.rs`
- Create: `harness/crates/lm-core/src/events.rs`; modify `harness/crates/lm-core/src/lib.rs`, `harness/crates/lm-core/src/agent.rs`, `harness/crates/lm-core/Cargo.toml` (tokio `sync`)
- Modify: `harness/crates/lm-core/tests/common/mod.rs` (`FakeModel::with_deltas`)
- Test: `harness/crates/lm-core/tests/events.rs`, `harness/crates/lm-model/tests/openai.rs`

**Interfaces:**
- Consumes: `Conversation` and `ConversationId` (Task 2).
- Produces:
  - `Delta::Restart`: the attempt that streamed the deltas before it failed, and a new attempt starts.
  - In `lm-core::events`:
```rust
pub const STREAM_CAPACITY: usize = 4096;

#[derive(Debug, Clone)]
pub enum RunEvent {
    /// Everything the store logs, published right after it is written.
    Stored(Arc<StoredEvent>),
    /// Live model output. Never stored.
    Delta { session: SessionId, delta: Delta },
}

#[derive(Debug, Clone, PartialEq)]
pub struct StoredEvent {
    pub conversation: Option<ConversationId>,
    pub session: SessionId,
    pub turn: u32,
    /// `None` when the store write failed; the event is still published.
    pub seq: Option<i64>,
    pub kind: EventKind,
    pub payload: Value,
}
```
  - `Agent::subscribe(&self) -> tokio::sync::broadcast::Receiver<RunEvent>`
  - `Agent::with_stream_capacity(self, n: usize) -> Agent` (for tests; the default is `STREAM_CAPACITY`)

- [ ] **Step 1: Write the failing tests** (`tests/events.rs`):
  - `every_stored_event_is_streamed_in_order`: subscribe, then run a goal with three tool calls. The `Stored` events drained from the receiver, as `(seq, kind, payload)`, equal the session's `timeline().events` exactly, seq 1..n in order.
  - `deltas_arrive_before_their_model_response`: with `FakeModel::with_deltas` (it sends `Reasoning(r)`, then `Text(t)`, then one `ToolCallStart` per call), for each model call:
    - its deltas come after its `model_request` and before its `model_response`;
    - the concatenated `Text` deltas equal the response text.
  - `tool_call_start_comes_before_the_stored_tool_call`.
  - `a_subscriber_that_never_reads_does_not_stall_the_run`: `with_stream_capacity(8)`, subscribe, and never read during a 10-call run.
    - The run ends `Done` within 5 s.
    - The receiver's next `recv` is `Err(Lagged(n))` with `n > 0`.
    - The store timeline is complete.
  - `no_subscriber_changes_nothing`: the same goal with and without a subscriber gives the same `RunResult` status and answer, and the same timeline kinds.
  - `lm-model/tests/openai.rs`: `restart_delta_marks_a_retried_attempt`. The mock answers 500, then a streamed `"hi"`. The deltas are `[Restart, Text("hi")]`.

- [ ] **Step 2: Run the tests and see them fail.** Run: `cargo test -p lm-core --test events -p lm-model --test openai`. Expected: compile errors.

- [ ] **Step 3: Implement**
  - **`Agent` owns** a `broadcast::Sender<RunEvent>`.
  - **`Log` publishes:** it carries the sender, the conversation id and the turn. `Log::event` appends to the store, then publishes `Stored`, whatever the append did. A send error (no subscribers) is ignored.
  - **`Caller::call`'s `on_delta`** publishes `Delta`.
  - **`OpenAiClient::chat`** calls `on_delta(Delta::Restart)` before every attempt after the first. Check `claude_cli.rs` for retries and do the same if it retries.
  - **Nothing in the loop waits on a subscriber.**

- [ ] **Step 4: Run the tests and see them pass.** Run: `cargo test --workspace`. Expected: all pass.

- [ ] **Step 5: Commit**: `harness: a live event stream from the loop`

---

### Task 4: Permission modes and approvals

**Files:**
- Create: `harness/crates/lm-core/src/permissions.rs`; modify `harness/crates/lm-core/src/lib.rs`, `harness/crates/lm-core/src/agent.rs`, `harness/crates/lm-core/src/conversation.rs`
- Modify: `harness/crates/lm-tools/src/lib.rs` (`command_preview`), `harness/crates/lm-tools/src/run_tests.rs` (one function builds the argv for both the call and the preview)
- Test: `harness/crates/lm-core/tests/permissions.rs`, `harness/crates/lm-tools/tests/run_tests.rs`, unit tests in `permissions.rs`

**Interfaces:**
- Consumes: `Conversation`, `resume` (Task 2); `EventKind::Approval`, `conversation_events` (Task 1).
- Produces (in `lm-core::permissions` unless noted):
```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PermissionMode { ReadOnly, WorkspaceWrite, FullAccess }
// as_str(): "read-only" | "workspace-write" | "full-access"
// FromStr error: unknown permission mode {s:?} (expected read-only, workspace-write or full-access)

pub enum Access { Allow, Refuse, Ask }
pub fn access(mode: PermissionMode, tool: &str) -> Access;
pub const READ_TOOLS: [&str; 8] = ["read_file", "list_dir", "glob", "grep", "web_search", "web_fetch", "find_symbol", "read_symbol"];
pub const WRITE_TOOLS: [&str; 2] = ["write_file", "edit_file"];
// Every other tool is a run tool: shell, run_tests, and any tool added later.

pub enum ApprovalAnswer { Reject, AllowOnce, AlwaysAllow } // as_str(): "reject" | "once" | "always"
pub struct ApprovalRequest { pub call_id: String, pub tool: String, pub command: String, pub folder: PathBuf }

#[async_trait]
pub trait Approver: Send + Sync {
    /// `None`: nothing here can answer.
    async fn ask(&self, req: &ApprovalRequest) -> Option<ApprovalAnswer>;
}
pub struct NoApprover;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AllowList { /* tools, shell first words, exact shell lines */ }
impl AllowList {
    pub fn allow(&mut self, req: &ApprovalRequest);
    pub fn covers(&self, req: &ApprovalRequest) -> bool;
}
/// First word of each command in a shell line; `None` when the line can't be checked (call D).
pub fn shell_words(command: &str) -> Option<Vec<String>>;
```
  - `Conversation` gains `pub mode: PermissionMode` and `pub allowed: AllowList`. `Conversation::new(workspace, mode)`.
  - `Agent::resume(&self, key: &str, mode: PermissionMode)`.
  - `Agent::with_approver(self, approver: Arc<dyn Approver>) -> Agent`. The default is `NoApprover`.
  - `Agent::run` uses Full access.
  - `lm_tools::command_preview(tool: &str, args: &Value, workspace: &Path) -> Result<String, String>`.

**Exact texts** (each is the tool result the model sees):
- Read only: ``Refused: `{tool}` is not allowed in read-only mode. Work with what you can read, and say what you would change.``
- Nothing can answer: ``Refused: `{tool}` needs the user's approval in workspace-write mode, and nothing here can answer. Do not retry this call.``
- Rejected: ``Refused: the user rejected this `{tool}` call. Do not retry it; continue without it, or finish and say what you need.``
- Cancelled while waiting: `cancelled while waiting for approval`

**Events:**
- A mode refusal logs `guard` with `{"guard": "permission", "action": "deny", "message": …}`.
- An ask logs `approval` `{"phase": "request", "call_id", "tool", "command", "folder"}`.
- Then it logs `approval` `{"phase": "answer", "call_id", "tool", "command", "answer", "waited_ms"}`. `answer` is one of `reject`, `once`, `always`, `none` (nothing could answer) or `cancelled`.
- A call the always-allow list covers runs with no approval events.

- [ ] **Step 1: Write the failing tests**

Unit tests in `permissions.rs`:
- `shell_words_splits_outside_quotes`:
  - `"cargo test"` gives `["cargo"]`;
  - `"cargo test && cargo fmt"` gives `["cargo", "cargo"]`;
  - `"a | b; c || d & e"` gives `["a", "b", "c", "d", "e"]`;
  - `"echo 'a && b'"` gives `["echo"]`;
  - `"echo \"x; y\" | wc -l"` gives `["echo", "wc"]`;
  - `"cargo test 2>&1 | tail -5"` gives `["cargo", "tail"]`;
  - each of these gives `None`:
    - `"echo $(x)"`, ``"echo `x`"``, `"diff <(a) b"`;
    - `"echo x > ~/.zshrc"`, `"sort < in"`;
    - `"FOO=1 cargo"`;
    - `"bash -c 'cargo test'"`, `"sudo make"`, `"find . | xargs rm"`, `"timeout 5 cargo test"`;
    - `""`, `"cargo test &&"`.

`tests/permissions.rs`:
- `access_matches_the_spec_table`: table-driven over all 3 modes and all 12 `BUILTIN_NAMES`, plus `"some_future_tool"`, which gets Refuse / Ask / Allow.
- `read_only_refuses_writes_and_runs`: in Read only, the model calls `write_file`, then `shell` (`touch marker`).
  - Both results are the Read-only text with `is_error`.
  - Neither file exists.
  - Two `guard` events show `permission` / `deny`.
- `workspace_write_asks_and_allow_once_runs_it`: a scripted approver answers AllowOnce. `shell` `echo hi` runs, and its result contains `hi`. The events are a request, then an answer `once`. A second identical call asks again (the approver count is 2).
- `always_allow_covers_the_first_word_for_the_conversation`: Always on `echo a`. Then `echo b` runs without asking, and `ls` asks.
- `compound_lines_ask_unless_every_command_is_allowed`: after Always on `echo a`:
  - `echo b && rm -rf x` asks;
  - `echo b; echo c` doesn't ask;
  - `echo $(whoami)` asks;
  - `FOO=1 echo b` asks;
  - `echo b > ../escape` asks.
- `always_on_an_uncheckable_line_allows_that_exact_line`: Always on `echo $(whoami)`. The identical line then runs without asking; `echo $(date)` asks.
- `reject_tells_the_model_the_user_refused`: the result is the Rejected text, and `touch marker` did not run.
- `nothing_can_answer_refuses`: with `NoApprover`, the result is the "nothing can answer" text, and the answer event is `none`.
- `full_access_never_asks`: the approver is never called, and `shell` runs.
- `the_deadline_pauses_while_waiting`: `deadline_s = 1`, and the approver sleeps 1,500 ms, then answers AllowOnce. The run ends `Done`, and the `end` event's `stats.approval_wait_s >= 1.4`.
- `cancel_while_waiting_ends_the_run_without_running_the_tool`: the approver never answers, and the token is cancelled after 100 ms.
  - The run returns `Cancelled` within 1 s.
  - `touch marker` didn't run.
  - The answer event is `cancelled`.
  - Every tool call in the history has a result.
- `always_allow_survives_resume`: Always on `echo a` in turn 1. A new agent resumes the conversation: `allowed` covers `echo z`, and turn 2 runs it without asking.
- `invalid_run_tests_arguments_are_not_asked`: `run_tests` with `path: "../outside"`. The approver isn't called, and the result is the tool's own path error.

`lm-tools/tests/run_tests.rs`:
- `preview_shows_the_cargo_command`, `preview_shows_the_pytest_command`. Each preview equals the argv that the call's own argv function builds for the same arguments, joined with spaces; an argument containing a space is wrapped in `'…'`. The JUnit report path is shown as `--junitxml=<report file>`.
- `preview_of_shell_is_the_command`: for `shell`, the preview is the `command` argument. Any other tool's preview is its arguments as compact JSON.

- [ ] **Step 2: Run the tests and see them fail.** Run: `cargo test -p lm-core --test permissions -p lm-tools --test run_tests`. Expected: compile errors.

- [ ] **Step 3: Implement**
  - **In `run_call`, for a registered tool:**
    1. `access(conv.mode, name)`. On Refuse, the result is the Read-only text, and a guard deny is logged.
    2. `guards.before_call`, unchanged.
    3. On Ask:
       - If `command_preview` fails, skip asking; the call fails by itself.
       - If `conv.allowed` covers the request, run the call.
       - Otherwise:
         - log the request (it is stored and published before the wait starts);
         - `select!` on `approver.ask` and the run's cancel token;
         - add the wait to the clock's paused time, then log the answer;
         - on AlwaysAllow, call `conv.allowed.allow(req)`.
    4. Compute the deadline's remaining time, then run the call.

    Refused and rejected calls keep `observed = Some(args)`, so `guards.observe` and loop detection see them, as they see guard denials today.
  - **The run clock:** `drive`'s `started: Instant` becomes a clock with `active() = started.elapsed() - paused`. Every deadline check uses `active()`, as does `Caller`'s remaining time. `stats.elapsed_s` stays wall time.
  - **Stats:** add `approval_wait_s` to the `end` event's stats, and `permission_mode` to the `goal` payload.
  - **Cancel during a wait:** push the cancelled result, then return `Stop::Cancelled`. The loop pads the remaining calls as it does today.
  - **`resume`** rebuilds `allowed` from the conversation's `approval` events with `answer == "always"`.

- [ ] **Step 4: Run the tests and see them pass.** Run: `cargo test --workspace`. Expected: all pass.

- [ ] **Step 5: Commit**: `harness: permission modes and approvals`

---

### Task 5: CLI: modes, resume, conversations, terminal approvals

**Files:**
- Modify: `harness/crates/lm-core/src/config.rs` (`permission_mode: Option<PermissionMode>`, default `None`), `harness/config/harness.toml` (a commented `# permission_mode = "workspace-write"` line documenting it)
- Modify: `harness/crates/lm-cli/src/main.rs`, `run.rs`, `chat.rs`
- Create: `harness/crates/lm-cli/src/approve.rs` (terminal approver and the shared stdin line source), `harness/crates/lm-cli/src/conversations.rs`
- Test: `harness/crates/lm-cli/tests/cli.rs`, `harness/crates/lm-core/tests/config.rs`, unit tests in `approve.rs`

**Interfaces:**
- Consumes: `PermissionMode`, `Approver`, `NoApprover`, `Agent::resume`, `Conversation` (Tasks 2 and 4); `Store::conversations` (Task 1).
- Produces:
  - `--permission <read-only|workspace-write|full-access>` on `run` and `chat`.
  - `labmate chat --resume <ID>`.
  - `labmate conversations [--store PATH]`.

**Behaviour:**
- **Mode:** `--permission` if given, else `harness.toml`'s `permission_mode`, else the command's default (Full access for `run`, Workspace write for `chat`).
- **`labmate run`** always uses `NoApprover`.
- **`labmate chat`** uses the terminal approver when both stdin and stderr are terminals (`std::io::IsTerminal`); otherwise `NoApprover`.
- **The terminal prompt,** on stderr: ``Allow {tool} `{command}` in {folder}? [y]es once, [n]o, [a]lways in this conversation: ``
  - `y`/`yes` is AllowOnce, `n`/`no` is Reject, `a`/`always` is AlwaysAllow. Case is ignored.
  - Anything else asks again.
  - End of input is `None`.
  - Goals and answers come from one stdin reader task, through a channel.
- **A new chat** prints `[conversation {id}]` on stderr once, after its first turn.
- **A chat without a terminal in Workspace write** prints this on stderr before the first goal: `labmate: no terminal to answer approvals; shell and run_tests will be refused (use --permission full-access to allow them)`.
- **`--resume`** takes a full id, a unique prefix, or `latest` (`Agent::resume`'s key).
- **`--resume`:**
  - prints `resuming "{title}" ({turns} turn{s}) in {workspace}` on stderr;
  - errors exit 2 with `labmate: ` and then:
    - the `ResumeError` text;
    - `conversation {id} works in {ws}; drop --workspace or pass that path`, when `--workspace` canonicalises to a different path;
    - `conversation {id} used model {m}, which models.toml no longer defines; pass --model`, when there's no `--model` and the stored one is gone.
- **`labmate conversations`** prints one line per conversation, newest first: `{id}  {turns} turn{s}  {title}`. With none, it prints `no conversations` on stderr and exits 0.

- [ ] **Step 1: Write the failing tests**

`cli.rs` (mock server as today):
- `run_defaults_to_full_access`: a scripted `shell` call (`touch marker`), then finish. The marker exists, the output matches today's format, and the exit code is 0.
- `run_in_workspace_write_refuses_shell`: with `--permission workspace-write`, there's no marker, and `labmate trace` shows `approval` lines `request shell: touch marker …` and `none after …`.
- `harness_toml_mode_applies_and_the_flag_beats_it`: with `permission_mode = "read-only"` in the test config, `write_file` is refused. With `--permission full-access` as well, it isn't.
- `chat_defaults_to_workspace_write_without_a_terminal`: with piped stdin, stderr has the no-terminal warning, `shell` is refused, and there's no marker.
- `chat_resume_continues_the_conversation`:
  1. Process 1 chats one goal; stderr has `[conversation <id>]`.
  2. Process 2 runs `chat --resume <id>` with a second goal.
  3. The first request the mock received for the second goal contains the first goal's user message and its answer.
- `chat_resume_latest_and_by_prefix`: `--resume latest` and `--resume <first 12 characters>` both continue the same conversation.
- `chat_resume_rejects_another_workspace`: exit 2 with the workspace message.
- `conversations_lists_newest_first`: two runs, then `labmate conversations` prints two lines, the newer first.
- `bad_permission_value_is_a_usage_error`: exit 2, and stderr names the three modes.

`lm-core/tests/config.rs`: `permission_mode_parses`. `"read-only"` parses to `ReadOnly`; `"admin"` fails, and the error names the three modes.

Unit tests in `approve.rs`:
- `prompt_repeats_until_a_known_answer`: lines `"maybe"`, `"A"` give AlwaysAllow, with two prompts written.
- `end_of_input_is_no_answer`.

- [ ] **Step 2: Run the tests and see them fail.** Run: `cargo test -p lm-cli -p lm-core --test config`. Expected: failures.

- [ ] **Step 3: Implement the behaviour above.** `setup` reads the conversation before choosing the model when `--resume` is given.

- [ ] **Step 4: Run the tests and see them pass.** Run: `cargo test --workspace`. Expected: all pass.

- [ ] **Step 5: Commit**: `cli: permission modes, chat --resume, conversations, terminal approvals`

---

### Task 6: Decision entry, docs, full check

**Files:**
- Create: `harness/docs/decisions/0NN-s2-5-app-seams.md` (the next free number after S3's entries)
- Modify: `harness/README.md`: conversations and resume, permission modes, and the event stream for embedders.
- Modify: `docs/superpowers/specs/2026-12-04-rust-harness-design.md`. Add S2.5 to the stages table, after S3: "Event stream, saved conversations, permission modes (from the UI design) | g1-g5 (Qwen), no regression against S3". Add its row to the run matrix: Qwen g1-g5, about 2 pod hours.
- Modify: `docs/superpowers/specs/2026-12-05-labmate-ui-design.md`: the S2.5 build-order row's "Done when" says "against S3" (amendment 1).

- [ ] **Step 1: Write the decision entry,** in the house format (question, options, picks, evidence, measurement):
  - calls A to I, each with what DeepSeek, prime-agent and Claude Code do, and the independent view;
  - the `config_hash` change;
  - that tools added later (S5's MCP tools) are run tools until classified;
  - `Measurement: pending the S2.5 run (Qwen g1-g5 against S3's Qwen config).`
- [ ] **Step 2: Update the README and both specs.**
- [ ] **Step 3: Run every check** from `harness/`: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` and `python -m pytest bench/tests -q`. Expected: all green.
- [ ] **Step 4: Bench check.** `git diff 71e1fbd -- harness/bench harness/config`. Expected: no change except the commented `permission_mode` line.
- [ ] **Step 5: Commit**: `docs: S2.5 decision, README, and S2.5 in the harness stages`

**Not in this plan:** the S2.5 pod run. It needs Zach's go, with its projection: Qwen g1-g5, 5 trials each, about 2 pod hours, about $1.40 at $0.69/h.
- **Config:** S3's `s3-qwen-on` arm sets, with g2 on the second search regime (`search_interval_ms=3000`, bing and brave).
- **Passes if** no goal drops by 2 or more passes out of 5 against the baseline in amendment 1, and no failing trace points to an S2.5 change.
- **Sharing the pod:** whether the run shares a pod session with decision 010's loop-guard fix and its e1/g2 re-measure is decided at that go.
