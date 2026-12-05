# Task 11 report: agent loop

## Implemented
- `lm-core/src/agent.rs`: `Agent`, `Status`, `RunStats`, `RunResult`, `run`, `run_in`. `finish.rs`: spec + answer parsing.
- Added ONE parameter: `Agent::new(..., system_prompt, model_name: String)`. Used for `new_session` and `config_hash` (FNV-1a 64-bit hex of `format!("{cfg:?}|{model_name}")`, documented in code).
- Deadline: model call bounded by `tokio::time::timeout`; tool call raced against remaining time, on expiry the child token is cancelled, the tool gets a 2s grace to kill its tree, then the run ends Blocked "deadline". Parent cancel -> `Cancelled` + Cancel event.
- Store errors: one stderr warning per run, run continues.
- Chat mode keeps history valid: calls skipped after `finish` get a "not run" ToolResult in history (no event logged, not counted).
- Empty-args string treated as `{}`. Tool results are capped before being logged and pushed.
- Blocked answer: "Stopped: <reason>. Last actions: list_dir ok, ...".
- lm-model: `#[derive(Serialize)]` on ToolSpec, ToolCall, Message, ChatRequest, Finish, Usage (no behaviour change).

## Tests (16 in lm-core/tests/agent.rs, fake in tests/common/mod.rs)
The 10 from the brief, plus finish_without_answer, cancel_during_model_call, model_error, refusal, empty_reply_nudged_once_then_blocked, run_in_reuses_history.

## RED
`cargo test -p lm-core` before implementation: compile failure `error[E0432]: unresolved import lm_core::agent` / `could not find agent in lm_core` (could not compile `lm-core` (test "agent")).

## GREEN (from harness/)
- `cargo fmt --all -- --check`; `echo $?` -> `fmt=0`
- clippy `-D warnings`: `Finished dev profile` with no warnings
- cargo test --workspace `test result:` lines: lm-core agent 16 passed; lm-core config 5; lm-model 3 + claude_cli 8 + claude_cli_env 1 + config 22 + openai 12; lm-store 7; lm-tools fs 8, search 2, shell 5, web 7; all others 0 failed.
- `python -m pytest harness/bench/tests -q -W error` -> `95 passed in 9.81s`

## Files
harness/crates/lm-core/{Cargo.toml, src/lib.rs, src/agent.rs, src/finish.rs, tests/agent.rs, tests/common/mod.rs}; harness/crates/lm-model/src/types.rs; harness/Cargo.lock (if changed).

## Self-review / concerns
- A `finish` ToolResult event is logged (content "finished"); the events test expects it.
- Tool-deadline path logs an error ToolResult, counted in failed_tool_calls.
- If `new_session` fails, session id is empty and all appends fail silently after one warning.
- No test for the tool-deadline path with a real shell (tests use list_dir only).

## Fix round 1
- Shared `pad_unrun` helper answers every remaining call on finish, deadline and cancel exits; cancel check (`child.is_cancelled()`) before each dispatch (R27).
- `blocked_answer` now only reads history from this goal's user message and skips `not run:` placeholders and `finish` results.
- Added `Registry::with_tool` (lm-tools, general-purpose builder) so tests can register a cancel-honouring `SlowTool`.
- New tests: deadline_during_tool_pads_remaining_calls, cancel_between_tool_calls_stops_and_pads, blocked_answer_lists_only_this_goals_real_calls; finish test extended to assert the "not run" result. 19 agent tests pass.
- Caveat: tests were written together with the fix, not watched failing first on the old code.

Output tails:
- fmt=0
- clippy: `Finished dev profile` (no warnings)
- cargo test --workspace: all `test result: ok`, lm-core agent `19 passed`, others unchanged, no FAILED
- pytest harness/bench/tests: `95 passed in 9.51s`
