# 015: The S2.5 seams: event stream, conversations, permissions

Date: 2026-12-06

## Question

The app (U1 in the UI design) needs three things from the harness that it does not have yet:

- a live stream of what a run does, for an embedder;
- saved conversations that can be continued after a restart;
- permission modes, so a run can ask before it runs a shell command or runs tests.

How should each one work? Calls A-I below are the choices the plan made. For each call this entry records what DeepSeek's harness (DS), prime-agent (PA) and Claude Code (CC) do, and what the independent view said. The notes on the three harnesses come from reading their docs and source; nothing was run. DS is described in plain words only.

## What the three harnesses do, and the calls

### A. Stream

- Options: a bounded broadcast that the loop never waits on; a channel the loop blocks on; a pull API the app polls.
- DS: an in-process event bus. Each durable event is pushed to listeners. Live token frames are separate and process-local. A client that reconnects repairs gaps from a page keyed by a durable sequence number.
- PA: one stream over a socket, with a 4,096-event broadcast ring that drops on lag. A client that lost its place takes a new snapshot; there is no replay buffer.
- CC: one stdout stream of JSON lines per process, with one consumer. The docs state no lag policy.
- Independent view: a `tokio::sync::broadcast` channel owned by the Agent (no size given). The store write stays inline, so every event has its seq. A lagged subscriber re-reads the store from its last seq.
- Pick: a broadcast channel of 4,096 events on `Agent` (`lm_core::events::STREAM_CAPACITY`). Stored events carry their seq. Deltas are live only. An approval request is stored before the loop waits on it, so a subscriber that catches up still finds it. Lost deltas are replaced by the stored `model_response`.

### B. History

- Options: rebuild history from the event log; save a snapshot after each turn; save a snapshot after each model call.
- DS: history is rebuilt from an append-only log, flushed before each model call and each top-level tool. An interrupted turn is closed with synthetic results.
- PA: a tree of messages, appended as they are made. A crash leaves unanswered tool calls, which the next request answers with "No result provided".
- CC: a JSONL transcript saved as the work goes. Resume restores from the last compaction and the messages after it. An interrupted turn is left as it is.
- Independent view: one snapshot row per conversation, overwritten in the same transaction that finishes the session. Rebuilding from events was rejected because compaction and nudges are not events.
- Pick: the full history is saved after every turn, as `{"format": 1, "messages": [...]}`, in the same transaction that finishes the turn's session. This covers blocked, cancelled and failed turns. After a crash, resume starts from the last finished turn and marks the orphaned session `interrupted`. If another process moved the conversation on, the save is skipped with a warning rather than overwriting the newer turn.
  - A conversation whose first turn never finished resumes from an empty history, and its unfinished session is marked `interrupted`.

### C. Sessions recorded before this change

- Options: migrate each old session into a conversation; keep old sessions in a separate list; drop them.
- DS: a format version with a chain of migrations. A newer file is refused.
- PA: a version field in the header, with migrations applied on load.
- CC: no schema number or migration is documented.
- Independent view: each old session becomes a one-turn conversation whose id is the session id, after the store is copied.
- Pick: the store is copied to `<file>.schema0.bak`, then each old session becomes a one-turn conversation with id = the session id. Such a conversation can be listed and traced. `--resume` refuses it: "was recorded before conversations were saved; ... it can't be continued". Sessions an older labmate writes later are converted the same way on the next open.

### D. "Always allow" for `shell`

- Options: allow only the exact line again; allow every command whose first word is allowed; allow a program in full.
- DS: the core approval is allow-once only. The browser card's "Always allow" is wired for computer use. The notes do not cover shell matching.
- PA: no approvals.
- CC: rules match the command text. A compound line needs every part allowed, and some wrapper commands are stripped before matching. Bash rules are saved per repository.
- Independent view: a first-word key for simple commands. Complex lines ask every time. Launchers never get "Always".
- Pick: a line is covered when every command in it starts with an allowed first word. The line is split outside quotes on `;`, `&&`, `||`, `|`, `&` and newlines. A line that cannot be split safely is covered only when it is allowed exactly. It is uncheckable when it contains a `$` or backtick outside single quotes (or inside double quotes), a `(` or `)` outside quotes, `<(` or `>(`, or a `<` or `>` other than `2>&1`; when a command starts with `NAME=value`; or when a command's first word is a launcher: `sh bash zsh dash fish env sudo doas xargs eval exec command nohup nice time timeout watch` (call D's 17), plus the reserved words and bash builtins listed under "Changes made during the build". "Always" covers the conversation, not the repository. Build detail (stricter than the plan's text) is under "Changes made during the build".

### E. Tools the table does not name

- Options: treat an unknown tool as a read; treat it as a run tool; trust the server's own "read-only" hint.
- DS: MCP tools go through the same registry and pipeline. The notes found no default by class.
- PA: no tool gate was found.
- CC: MCP tools follow the same permission flow. An unmatched MCP tool asks in Manual mode (stated in the docs as "most actions"; not stated for MCP tools in so many words).
- Independent view: an access default of run (`Exec`) on the tool trait, so an undeclared tool is treated like `shell`. A test fails when a built-in has no explicit class.
- Pick: a tool that is neither a read nor a write is a run tool: refused in read-only, asked in workspace-write, allowed in full-access. "Always" covers its name only. The server's hints are not trusted.

### F. Order of checks for one tool call

- Options: ask first, then check the guards; check the guards, then ask; check the mode last.
- DS: approval is asked in `tools/pre-execute`, before the execution wrappers that hold the timeouts.
- PA: not covered.
- CC: some prompts appear in every mode, even bypass (explicit ask rules, a critical-path `rm`).
- Independent view: mode refusal, then the guards' before-call checks, then the ask, then the remaining deadline recomputed.
- Pick: mode refusal, then the guard checks, then the ask. A call a guard denies is never put to the user. The deadline's remaining time is computed after any approval wait. A refused or rejected call still goes through loop detection. A `run_tests` call whose arguments are invalid is not asked about: its approval preview fails, so it runs and fails on its own.

### G. Resume

- Options: use the current directory for the workspace; use the recorded one; refuse any change. For the model: keep the old one or allow a switch.
- DS: resume appends synthetic closers. A call with no result reads as "outcome unknown", which tells the model to check side effects.
- PA: unanswered calls get the text "No result provided".
- CC: resume restores the model and the permission mode, but not the MCP configuration or the `--allowedTools` and `--add-dir` flags.
- Independent view: use the recorded workspace, refuse a different one, and allow a model switch with a note.
- Pick: `--resume` takes a full id, a unique prefix, or `latest`. Without `--workspace`, the conversation's recorded workspace is used. A `--workspace` that differs is an error. The model is `--model` if given, else the conversation's. "Always" rules are rebuilt from the stored approval answers.

### H. CLI surface

- Options: a list command or none; a rename and delete from the CLI or only from the store.
- DS and PA: not covered in the notes. CC resumes a session by id.
- Independent view: a `labmate chats` list with id, time, turns, workspace and title; no CLI delete, because deletion needs a confirm step and a running check that belong in the store first.
- Pick: `labmate conversations` lists ids, turn counts and titles, newest first. The name differs from the independent view's suggestion and was chosen in the build. Rename and delete are store methods for the app; there are no CLI commands for them. `labmate chat` without a terminal, in workspace-write, warns at the start that `shell` and `run_tests` will be refused.

### I. Retries mid-stream

- DS, PA and CC: not covered in the notes.
- Independent view: a retry marker in the delta type, so a live view can drop the failed attempt's text.
- Pick: the model client sends `Delta::Restart` before each retry. The OpenAI-compatible client and the `claude_cli` client both do. A live view drops the text from the failed attempt when it sees `Restart`.

## Changes made during the build

These are the build's rulings and findings. Each one changes or tightens a call above.

- **Call B, the turn count.** `conv.turns` advances only when `finish_turn` saves the turn. If another writer moved the conversation on, the stale writer's later turns stay unsaved, and it warns each turn. Advancing anyway would let the stale writer overwrite the newer history on its next turn.
- **Call C, the migration.**
  - The schema-0 backup is copied to a unique temp file, then published with a hard link at `<file>.schema0.bak`. A racing open never deletes or half-writes another process's backup, so a file at the backup name is always complete.
  - The switch to WAL retries while the database is BUSY (about 10 ms apart, up to 5 s).
  - A race harness found 0 failures in 700 runs. Before the fix, 188 of 300 races lost the backup.
  - A filesystem without hard links (exFAT, some network mounts) cannot open a schema-0 store. It fails safe.
- **Call D is stricter than written.** Every rule below adds prompts. None covers more than call D does.
  - A command whose first word is a shell reserved word makes the line uncheckable: `! { } if then elif else fi for select while until do done case esac function coproc in [[ ]]`. Why: "Always" on `if true; then echo a; fi` covered `if true; then rm -rf x; fi`.
  - Launchers are matched by basename, so `/bin/bash` and `\sudo` count. The list is call D's 17 (`sh bash zsh dash fish env sudo doas xargs eval exec command nohup nice time timeout watch`) plus `ksh`, `source`, `.`, `su`, `builtin`, `let`, `declare`, `typeset` and `local`: 26 names in all, as `WRAPPERS` in `lm-core/src/permissions.rs` lists them.
  - Every bash builtin is uncheckable except a safe set: `echo cd pwd true false : test [ exit return break continue shift set wait kill type dirs pushd popd times help ulimit umask getopts`. Why: `trap`, `export`/`readonly` with `PS4` and `set -x`, `read 'a[$(…)]'`, `alias`, `[[ 'a[$(…)]' -eq 0 ]]`, `let`, `declare -i`, `printf -v PS4` and `jobs -x` each ran commands on macOS `/bin/sh` (bash 3.2) while the line looked checkable.
  - Redirects: only the exact `2>&1`, followed by a boundary, is allowed. Any other `<` or `>` makes the line uncheckable. Why: `echo hi >&1x` wrote a file, and `>&1/../x` could write outside the workspace.
  - Also uncheckable: a `$` or backtick outside single quotes or inside double quotes, a `(` or `)` outside quotes, and any empty segment (such as a trailing `;` or `&`).
  - Known limits: "Always" on a program such as `awk`, `find`, `sed`, `python`, `make` or `cargo` lets that program run any command through its own arguments. On hosts whose `/bin/sh` is bash 4 or 5 (some Linux), `test -v`, `[ -v`, `unset 'a[…]'`, `printf -v` and `mapfile -C` may run commands. Only bash 3.2 was available to test. Labmate is Mac-only for now.
- **Terminal approvals.** Lines typed before a question are discarded, with a note, so a typed-ahead `y` or `a` cannot approve an unseen command. A question that cannot be written is a refusal. Residual: a paste of more than 16 lines during a turn can still put a bare `y` or `a` behind the drain.

## Consequences

- **`config_hash` changes once,** at S2.5, because `HarnessConfig` gained `permission_mode`.
- **Tools added later** (S5's MCP tools, embedder tools) are run tools, refused or asked, until someone classifies them (call E).
- **Workspace-write with nothing to answer** (`labmate chat` without a terminal) refuses `run_tests`. The verification guard is on by default, so a coding goal there ends `blocked` with "code edits never verified". That is deliberate and honest. Use `--permission full-access` to run tests unattended.
- **Rules for stream consumers** (the app):
  - On `Delta::Restart`, drop that attempt's text.
  - If the last attempt fails partway through, no `Restart` and no `model_response` follow. Drop any pending deltas on the next `Stored` event after a `model_request`.
  - A subscriber that stops reading holds up to 4,096 events, and a `model_request` carries the full history. Drop the receiver when you stop reading.
  - After `Lagged`, re-read the store for each session of the conversation (`Store::conversation_sessions`) from the last seq you saw for that session. `seq` counts within a session.

## Measurement

The baseline is S3 at 7a46574: `s3-qwen-on-2026-12-06` for g1 and g3-g5, and `s3-qwen-g2b-on-2026-12-06` for g2 (the second search regime). The rule: no goal drops by 2 or more passes out of 5 against that baseline. The run was Zach's go, with its projection (about 2 pod hours, about $1.40 at $0.69/h).

Measured 2026-12-07 at 9df87e3, before decision 010's loop-guard fix: run `s25-qwen-on-2026-12-07`, on an RTX A6000 with the same llama.cpp build, GGUF and server flags as the baseline. 38 pod minutes, $0.41.

| Goal | S2.5 | S3 baseline |
|---|---|---|
| g1 | 5/5 | 5/5 |
| g2 | 0/5 | 1/5 |
| g3 | 5/5 | 5/5 |
| g4 | 5/5 | 5/5 |
| g5 | 5/5 | 5/5 |

- **The rule holds.** No goal dropped by 2 or more. g2's one-pass drop is inside both intervals ([0.00, 0.43] against [0.04, 0.62]).
- **g2:** all 5 trials were valid, with no search failures, on bing and brave at `search_interval_ms=3000`, as in the baseline.
  - Two blind Opus judges each graded all five and agreed on every verdict. Every fail is rubric item 2: a claim its cited source does not support.
  - The supported share was 0.79, against 0.84.
  - There were 2 citation refusals (3 in the baseline) and 9 compaction passes (7 in the baseline).
- **The S2.5 parts ran on the real path.** Every trial's store holds its conversation, with its history and `turns` 1, and guard events still reach the log.
- **Scope denials:** g1 had none, against 6 in the baseline. Qwen made fewer tool calls (30 against 48 across the five trials) and tried no out-of-scope edits.
