# Labmate harness

A new agent harness for Labmate, written in Rust. It runs one goal against a model behind an OpenAI-compatible server, using tools for files, search, shell and the web. It records every run in a SQLite event store. It is built in stages, and each stage is measured on a fixed benchmark before it is kept.

The old Python/TypeScript harness is untouched and is not part of this benchmark.

There is also a desktop app that runs this harness in a window: see [app/README.md](../app/README.md).

## Build and run

```bash
cd harness
cargo build --release
./target/release/labmate run "Review ab_buggy.py for bugs, then fix it." \
  --workspace ./some-dir --model qwen38-27b --json
```

Flags of `labmate run`: `--workspace`, `--model`, `--config`, `--store`, `--set KEY=VALUE` (repeatable), `--json`. With `--json` it prints one JSON object (status, answer, call counts, token usage).

## Config

Config lives in `harness/config/` (override with `--config` or `$LABMATE_CONFIG`):

- `harness.toml`: iteration and time limits, tool list, default model, path of the system prompt, the `[guards]` and the `[context]` budget.
- `models.toml`: one table per model (endpoint, context window, token limits, samplers, thinking budgets, including `summary_budget` for the context summary call). Model-specific settings live here, not in code.
- `prompts/`: the system prompt, the context summary template (`summary.md`), and the optional rule files listed in `prompt_rules` (default: `prompts/cite_sources.md`). `fail_loudly.md` and `scope.md` ship switched off (decisions [011](docs/decisions/011-failure-text-blocks-verification.md) and [012](docs/decisions/012-edit-time-scope-check.md)).

### Overriding config per run (`--set`)

`labmate run` and `labmate chat` take `--set KEY=VALUE` (repeatable) to override a `harness.toml` setting for one run without editing the file. The value is parsed as TOML, so strings need quotes.

```bash
./target/release/labmate run "..." --model qwen38-27b --set guards.citations=false
./target/release/labmate run "..." --model qwen38-27b --set 'prompt_rules=[]' --set guards.enabled=false
./target/release/labmate run "..." --model qwen38-27b --set "prompt_rules=['prompts/cite_sources.md']"
```

### Guards

Guards are checks on the run's own tool calls, the files in the workspace and the answer text. They never call the model. A text-only final reply goes through the same checks as `finish`. Every guard action is logged as a `guard` event (`guard`, `action`, `message`) and refusals are counted in the run's `guard_refusals`. They live in the `[guards]` table of `harness.toml`; everything is on by default, and `guards.enabled = false` turns them all off.

| Guard | Switch | What it does |
|---|---|---|
| verification | `guards.verification` | After a code edit, `finish` is refused until a passing `run_tests`, or a `shell` command that runs a test runner, or an interpreter on a command naming an edited file, exiting 0, has happened since the last edit. A `shell` run counts only when its exit code is the runner's: the runner or interpreter is the first word of an `&&`-segment of the command's last statement, with no `|`, `||` or background `&` after it. A line ending in `&&`, `||` or `|` continues onto the next line, and `#` comments are ignored. A `shell` run that exits 0 still doesn't count when its output matches one of `guards.failure_markers` (a Python traceback, "tests failed", "N failed", `test result: FAILED`, `panicked at`; a count of `0` is ignored), and the refusal quotes the matched line; `guards.failure_markers = []` restores S2's rule. A no-op edit is not an edit. After `max_refusals` refusals, the next unverified `finish` ends the run as `blocked`; the model's answer is kept in the result but marked "not verified". |
| read before edit | `guards.read_before_edit` | Before it runs, an `edit_file` or `write_file` on an existing file is refused unless the model has read it (`read_file` or `read_symbol`) or written it itself since it last changed. A read later masked by context trimming or replaced by a summary no longer counts, and the refusal says so: `<path>: your earlier read was dropped to save context; read it again before editing.` The refused call doesn't run and counts as a failed tool call, not a refusal. |
| scope | `guards.scope` | Before it runs, the first edit to an existing file that the goal doesn't name and the run didn't create is refused once; repeating it goes through. Off for a goal that names no file. Edits made through `shell` aren't seen. Counted like read-before-edit. |
| deliverable | `guards.deliverable` | If the goal names a file to produce and it is missing or empty, `finish` is refused once. |
| research | `guards.research` | On a research goal, `finish` is refused once if no source was fetched. `guards.research_patterns` lists the regexes that mark a goal as research. |
| citations | `guards.citations` | On any run that fetched or saw a URL with a path (research or not), `finish` is refused once if it cites fewer than 2 URLs the run fetched or saw. Bare `domain.tld/path` links count; arXiv ids do not. |
| loop detection | `guards.loop_detection` | The `loop_repeat`-th identical call (default 3) gets a nudge; the next one ends the run as `blocked`. Identical means the same tool, arguments and result; for tools other than `write_file`/`edit_file` it also means no successful `write_file`/`edit_file` happened in between, so the same failing `run_tests` after a new edit is progress. Repeating the identical edit itself still counts as a loop. |

Other keys: `guards.max_refusals` (default 2). The citation prompt rule has its own switch: remove `prompts/cite_sources.md` from `prompt_rules` (`--set 'prompt_rules=[]'`).

### `run_tests`

A tool that runs the project's tests (pytest, or `cargo test` for Rust) and returns pass/fail/skip counts plus the first failures with `file:line`. It is in the default `tools` list. Prefer it over `shell` for running tests. In a Cargo workspace, `package` tests one crate (`cargo test -p <package>`); without it every crate in the workspace is built and tested.

## Conversations and resume

`labmate chat` keeps one conversation: each line read from stdin is a turn, and the history carries across turns. The conversation is saved after every turn, including blocked, cancelled and failed turns.

```bash
labmate chat --workspace ./some-dir                  # starts a conversation; prints "[conversation <id>]"
labmate conversations                                # ids, turn counts and titles, newest first
labmate chat --resume <id|prefix|latest>             # continues it
```

- `--resume` takes a full id, a unique prefix, or `latest`. A prefix that matches more than one conversation is refused; use more of the id.
- A conversation keeps its workspace. Without `--workspace`, `--resume` uses the recorded folder. A `--workspace` that differs from it is an error.
- The model is `--model` if given, else the conversation's model. The model must still be defined in `models.toml`.
- A conversation whose history was not saved is listed, but it cannot be continued. Such conversations come from sessions recorded before this change, and `labmate trace <id>` shows their events.
- A conversation whose first turn never finished resumes from an empty history, and its unfinished session is marked interrupted. Its row is created when turn 1 starts and its history is saved only when a turn finishes, so such a conversation is listed with 0 turns. Every `labmate run` killed before it finishes leaves one, bench trials included.
- Resuming marks a session of that conversation as `interrupted` when it is still `running` and its turn comes after the conversation's saved turns. A refused resume marks nothing.
- Opening a store file from before conversations were added copies it to `<file>.schema0.bak` first, then migrates it. Each old session becomes a one-turn conversation.

## Permission modes

A permission mode sets what a run may do without asking.

| Mode | Reads, search, web | `write_file`, `edit_file` | `shell`, `run_tests` |
|---|---|---|---|
| Read only | allowed | refused | refused |
| Workspace write | allowed | allowed | ask |
| Full access | allowed | allowed | allowed |

- Names: `read-only`, `workspace-write`, `full-access`.
- Defaults: `labmate run` and the benchmark use Full access, which is the behaviour before this change. `labmate chat` and the app use Workspace write.
- Precedence: `--permission` beats `permission_mode` in `harness.toml`, which beats the command's default.

```bash
labmate chat --permission read-only
```

```toml
# harness.toml
permission_mode = "workspace-write"
```

File tools stay confined to the workspace in every mode.

When a call must ask, the terminal shows:

```text
Allow shell `<command>` in <folder>? [y]es once, [n]o, [a]lways in this conversation:
```

- `y` runs this call once. `n` refuses it, and the model is told not to retry it.
- `a` runs it and allows the same thing for the rest of the conversation. For `shell`, that covers the command's first words; a line that the harness cannot split safely is allowed only exactly. "Always" survives a restart, because resume rebuilds it from the saved answers.
- The run waits for the answer, and the time limit does not run while it waits.
- Lines typed before the question are discarded, with a note. They cannot answer it.
- Where nothing can answer (`labmate run`, `--json`, or `labmate chat` with no terminal), a call that would ask is refused.
- In workspace-write with no terminal, `shell` and `run_tests` are refused, and `labmate chat` warns about this when it starts. A coding goal then ends `blocked`, since its edits are never verified. Use `--permission full-access` to run tests unattended.

## The event stream for embedders

An embedder such as the app reads a live stream of a run. It gets it from `Agent::subscribe`:

```rust
let mut events = agent.subscribe();   // before the run starts; earlier events are not seen
```

It returns a `tokio::sync::broadcast::Receiver<lm_core::events::RunEvent>`. The channel holds 4,096 events (`STREAM_CAPACITY`). The loop never waits for a subscriber.

- `RunEvent::Stored(Arc<StoredEvent>)`: everything the store logs, published after the store write. `seq` is the store sequence number within its session, or `None` if the write failed.
- `RunEvent::Delta { session, delta }`: live model output (text, reasoning, tool-call starts, tool-call arguments as they stream, restarts). Deltas are never stored.

Rules for a consumer:

- On `Delta::Restart`, drop the text from that attempt. The reply is what comes after the restart.
- `Delta::ToolCallArgs { index, fragment }` is raw JSON text of that call's `arguments`, after its `ToolCallStart` for the same `index`. The fragments of one call join to the `arguments` the reply ends up with. Empty fragments are not sent. A `Restart` drops them with the rest of the attempt. `claude_cli` sends none, since it has no partial output.
- If the last attempt fails partway through, no `Restart` and no `model_response` follow. Drop pending deltas when the next `Stored` event after a `model_request` arrives.
- The `end` event is published before the turn is saved. Read the conversation after `run_turn` returns, not on `end`.
- `RunResult::saved` is true only when the turn's history was saved to the conversation. It is false when another writer moved the conversation on during the turn (the turn is then in the store, with its session and events, but not in the conversation's history), when the store failed to save it, and when the turn has no conversation. A turn that was cut off (the process was killed) has no `RunResult`: its session stays `running` or `interrupted`, and its history was not saved.
- Deltas from a summary call are not the reply. A `model_request` with a `purpose` is a summary call. Attribute each delta to the `model_request` before it, and skip the deltas of a request that has a `purpose`.
- A subscriber that falls behind gets `Lagged`. Then re-read the store for each session of the conversation (`Store::conversation_sessions`) from the last seq you saw for that session, and go on from there. `seq` counts within a session and restarts at 1 in each turn. Lost deltas are replaced by the stored `model_response`.
- An approval request is stored before the loop waits for an answer. A subscriber that catches up finds the pending request in the store as an `approval` event.
- A subscriber that stops reading still holds up to 4,096 events, and each `model_request` carries the full history. Drop the receiver when you stop reading.

## Benchmark

`bench/` runs the same goals against any harness and any model.

- g1: fix a bug in `ab_buggy.py`.
- g2: research question (needs SearXNG, which runs on the Mac; judged blind).
- g3: write a LaTeX paper skeleton.
- g4: write tests for a factorial function and fix the bug.
- g5: fix a bug in `ab_multi.py`.
- e1: re-implement one removed function of the Rust game engine. Build the base copy first with `python bench/e1/make_e1.py build`.

```bash
python bench/run.py run --harness labmate --model qwen38-27b --goals g1,g3,g4,g5 --trials 5 --out bench/runs/<name>
python bench/run.py summarize bench/runs/<name>
python bench/run.py judge bench/runs/<name>          # list trials that need a verdict
```

An e1 trial is skipped (no result row) when `$LABMATE_BENCH_DIR/e1-base` hasn't been built, so build it first with `bench/e1/make_e1.py build`.

`bench/run.py run` takes `--set KEY=VALUE` (repeatable) and passes it to every labmate trial, so one run directory is one arm. `--harness labmate` uses `harness/target/release/labmate` and `--config harness/config`. Point `--harness-config DIR` at another config directory. Runs marked `--plumbing` check the wiring only and never go in the table below; a model whose provider is `claude_cli` is always tagged that way. `--model` is required with `--harness labmate`. The runner gives each trial `--deadline-s (cap - 20)` so the harness ends "blocked: deadline" before the runner's cap kills it, stops after 3 consecutive `model_error` trials (a context overflow, an answer mentioning `context size`, `context length` or `exceed_context`, resets the count; it is still recorded as `model_error`), and aborts on the first trial that exits 2. Each run directory holds a copy of the config, the git state and, for labmate, the binary's sha256 (`meta.json`).

### Pod billing safety

`bench/pod/create_pod.sh <hours>` arms `hard_stop.sh` in its own session and checks it is alive; if it is not, the pod is deleted at once. The hard stop retries removal with backoff (30 s, 60 s, 120 s, then every 120 s, 30 min at most) and fires a macOS notification if the pod is still there. For a pod-side backstop, run `BACKSTOP_MINUTES=<hours*60+15> bash setup.sh` on the pod (create_pod.sh prints the number).

### S2 pod run

All six arms run on one pod with both GGUFs from `models.lock` (about 2 pod-hours, about $1.40-2.20, with a 3 h hard stop). It ran on 2026-12-05: 2 h 22 min, $1.63 (results below; the g2 cells of four arms are invalid, decision 008). `<date>` is the run date and `<price>` the pod's hourly price. Each command is run from `harness/`. The fourth cell of the g2 2x2 is the g2 row of `s2-qwen-on`.

```bash
# Qwen, defaults (all on)
python bench/run.py run --harness labmate --model qwen38-27b --goals g1,g2,g3,g4,g5 --trials 5 \
  --out bench/runs/s2-qwen-on-<date> --server-info bench/.pod/server-info.json --price-per-hour <price>

# Qwen g2: prompt rule on, citation guard off
python bench/run.py run --harness labmate --model qwen38-27b --goals g2 --trials 5 \
  --set guards.citations=false \
  --out bench/runs/s2-qwen-g2-rule-only-<date> --server-info bench/.pod/server-info.json --price-per-hour <price>

# Qwen g2: guard on, prompt rule off
python bench/run.py run --harness labmate --model qwen38-27b --goals g2 --trials 5 \
  --set 'prompt_rules=[]' \
  --out bench/runs/s2-qwen-g2-guard-only-<date> --server-info bench/.pod/server-info.json --price-per-hour <price>

# Qwen g2: neither
python bench/run.py run --harness labmate --model qwen38-27b --goals g2 --trials 5 \
  --set 'prompt_rules=[]' --set guards.citations=false \
  --out bench/runs/s2-qwen-g2-neither-<date> --server-info bench/.pod/server-info.json --price-per-hour <price>

# Switch the pod to Gemma (the Qwen arms are done). On the pod:
#   bash /root/work/pod/serve.sh gemma-4-26B-A4B-it-UD-Q4_K_XL.gguf
# Then copy /root/work/server-info.json back to bench/.pod/server-info.json again. run.py warns
# when the server's GGUF does not match --model's family.

# Gemma 4 26B-A4B, guards off
python bench/run.py run --harness labmate --model gemma4-26b-a4b --goals g1,g2,g3,g4,g5 --trials 5 \
  --set guards.enabled=false --set 'prompt_rules=[]' \
  --out bench/runs/s2-gemma-off-<date> --server-info bench/.pod/server-info.json --price-per-hour <price>

# Gemma 4 26B-A4B, defaults
python bench/run.py run --harness labmate --model gemma4-26b-a4b --goals g1,g2,g3,g4,g5 --trials 5 \
  --out bench/runs/s2-gemma-on-<date> --server-info bench/.pod/server-info.json --price-per-hour <price>
```

## S3

### What S3 adds

The harness features below, except the bug fixes, are set in `harness.toml`, and `--set` changes them for one run. `bench/plans/s2-config.sets` holds the `--set` lines that switch S3's context budget, guards, markers and symbol tools off and cap tool output at 16,000 chars as S2 did, for an S2 baseline arm.

- **A context budget** (`[context]`, decision [010](docs/decisions/010-context-trim-then-summary.md)). The prompt room is `context_window - max_tokens`.
  - Above `compact_at` (0.70) of it, old tool results become stubs until the estimate is down to `compact_to` (0.45). The last `keep_recent` (3) stay whole, and a `[context note]` lists the files changed, the last test run and the sources seen.
  - `keep_files` (true) keeps the task's own files in view: at each pass and after a summary, the note also holds the current text of the files the goal names and the files the run changed, up to `keep_files_share` (0.30) of the prompt room; a file over the budget is listed by path only. Such a file's old read result becomes a stub that points at the note, and the read-before-edit guard counts the note's copy as a read. Reads shorter than `min_read_chars` (2000) are never stubbed, unless the file is kept. A stub names the file and the line range that was read.
  - If that isn't enough, one model call writes a summary from `prompts/summary.md`, using `summary_budget` and `summary_max_tokens`. A reply with no text, or a summary no shorter than the turns it would replace, is not applied (`applied: false` in its `compaction` event), and the run goes on.
  - A server overflow error compacts once and retries the turn.
  - Each pass is a `compaction` event, and `labmate run --json` reports `compactions` and `summaries`. A summary call is a model call: it counts toward `max_iterations`. `context.enabled = false` sends history unchanged, as in S2.
- **The full tool output in the event log** (`full_content`, up to `tool_output_max_chars`). History keeps the 16,000-char cap.
- **`find_symbol` and `read_symbol`:** a tree-sitter index of Rust, Python, C# and TypeScript definitions, built on first use and refreshed by file time. Drop both from `tools` to remove them.
- **Two pre-call guards,** read-before-edit and the scope check (decision [012](docs/decisions/012-edit-time-scope-check.md)), and **failure markers** for shell verification (decision [011](docs/decisions/011-failure-text-blocks-verification.md)). See the guards table above.
- **Bug fixes, always on:**
  - A no-op edit is not an edit.
  - `web_search` reports a backend failure (no results with engines down, an HTTP 429 or 5xx, a connection error) as an error after one retry `search_retry_ms` later. It also spaces requests `search_interval_ms` apart.
  - `run_tests` takes a cargo-only `package` argument (`cargo test -p <package>`), so one crate of a Cargo workspace can be tested without building the others. e1's `cargo test -p optcg_core copy::` is `run_tests {path: "engine", package: "optcg_core", filter: "copy::"}`.
  - When cargo exits non-zero after tests ran and none failed, `run_tests` says `cargo exited with code N after M tests ran and none failed: a test binary crashed or could not start`, with cargo's stderr tail. It is still an error with `passed: false`.
- **Only the model runs on the pod** (decision [013](docs/decisions/013-only-the-model-on-the-pod.md)). SearXNG, the harness, the bench, e1's cargo builds and judging run on the Mac.
- **In the bench:**
  - a canary search before every search trial: a trial that fails it is `search_down`, never runs, and is left out of every count;
  - `searches` and `search_failures` per trial, and `summarize`'s `valid` count per goal (trials with `search_failures == 0`; `-` for a search goal's run from before they were counted);
  - `run.py matrix`, which runs several arms interleaved trial by trial;
  - graded g2 verdicts, blind judging and `run.py effects`;
  - e1's own limits (`sets` in `goals.toml`).

### SearXNG on the Mac

Everything lives under `$LABMATE_BENCH_DIR/searxng`. `$LABMATE_BENCH_DIR` is a folder outside the repo, which also holds e1's engine copy. Run from `harness/`:

```bash
export LABMATE_BENCH_DIR=<folder outside the repo>
bash bench/search/searxng.sh install   # once: the commit in searxng.lock, a venv, settings.yml (downloads)
bash bench/search/searxng.sh start     # 127.0.0.1:8888, the harness.toml searxng_url
bash bench/search/searxng.sh status    # "ok" when a canary query returns results
bash bench/search/searxng.sh stop
```

The `settings.yml` that `install` writes turns duckduckgo and google cse off and turns brave, bing, mojeek, startpage and wikipedia on; of those, bing and brave register as general web engines. In the S3 run, SearXNG's default settings had only duckduckgo and google cse as real web engines, and both stopped answering the home IP after about two g2 blocks: CAPTCHAs and "too many requests" (decision [013](docs/decisions/013-only-the-model-on-the-pod.md)). An existing `settings.yml` is kept, secret key and all, so an install from before that needs the `engines:` block added by hand.

### The pod

```bash
# On the Mac, from harness/: rent the pod; the hard stop is armed for <hours> and checked.
bash bench/pod/create_pod.sh <hours>   # prints POD <id> PRICE <$/h> PROJECTED <$>

# Copy bench/pod/ to /root/work/pod/ on the pod (its SSH address is in the RunPod console). On the pod:
#   BACKSTOP_MINUTES=<hours*60+15> bash /root/work/pod/setup.sh   # llama.cpp b12942 and the GGUFs; ends "setup done"
#   bash /root/work/pod/serve.sh Qwen3.8-27B-UD-Q4_K_M.gguf       # writes /root/work/server-info.json
# Copy /root/work/server-info.json back to bench/.pod/server-info.json. Then, on the Mac:
bash bench/pod/tunnel.sh <ip> <ssh port>   # localhost:18000 -> the pod's llama-server

# When the runs are done (for S3, after the valid-trial check in "S3 pod run" below), delete
# the pod now instead of waiting for the hard stop:
bash bench/pod/hard_stop.sh --now <pod id> 0
```

### S3 pod run

Two plan files, one per model, each run with `run.py matrix`. Their optional arms (decision [014](docs/decisions/014-s3-measurement-arms.md)) are chosen at the go and left out with `--skip-arm <name>`: `s3-qwen-s2config` in the Qwen plan, and `s3-gemma-g2-rule-only`, `s3-gemma-g2-guard-only` and `s3-gemma-g2-neither` in the Gemma plan. `caffeinate -i` keeps the Mac awake while the harness, SearXNG and e1's cargo builds run on it. Run from `harness/`, with `LABMATE_BENCH_DIR` set and `searxng.sh status` saying `ok`. It ran on 2026-12-06 with the base and `s3-qwen-s2config`: 3 h 49 min, about $2.63 (results below; the g2 2x2 ran twice, decision [013](docs/decisions/013-only-the-model-on-the-pod.md)).

```bash
# Qwen: g1, g3, g4, g5, the g2 2x2, then e1 last
caffeinate -i bash -c 'python bench/run.py matrix bench/plans/s3-qwen.toml --runs-dir bench/runs --date <date> \
  --server-info bench/.pod/server-info.json --price-per-hour <price>'

# Before switching: the valid-trial check below, for the Qwen arms.
# Switch the pod to Gemma. On the pod:
#   bash /root/work/pod/serve.sh gemma-4-26B-A4B-it-UD-Q4_K_XL.gguf
# Then copy /root/work/server-info.json back to bench/.pod/server-info.json again.

# Gemma: g1, g3, g4, g5, then g2 last (with its optional 2x2)
caffeinate -i bash -c 'python bench/run.py matrix bench/plans/s3-gemma.toml --runs-dir bench/runs --date <date> \
  --server-info bench/.pod/server-info.json --price-per-hour <price>'
```

Each arm gets its own run directory, `bench/runs/<arm>-<date>`. A matrix stops every arm on a trial that exits 2, or after 3 `model_error` trials in a row across arms (context overflows excluded).

Before deleting the pod, count the valid trials in every cell (an arm's goal). A valid trial is not `search_down` and has `search_failures == 0`: its searches all worked, and an unreadable event log (unknown counts) is not valid. `summarize`'s `valid` column counts them per goal (every trial of a goal that doesn't search is valid); for the g2 2x2, `effects`' `search fail>0` and `unknown` columns are the invalid trials per cell. Check each model's arms after its matrix, while that model is still served:

```bash
# Add bench/runs/s3-qwen-s2config-<date> if that arm ran.
python bench/run.py summarize bench/runs/s3-qwen-on-<date> bench/runs/s3-qwen-g2-rule-only-<date> \
  bench/runs/s3-qwen-g2-guard-only-<date> bench/runs/s3-qwen-g2-neither-<date>
python bench/run.py effects bench/runs/s3-qwen-on-<date> bench/runs/s3-qwen-g2-rule-only-<date> \
  bench/runs/s3-qwen-g2-guard-only-<date> bench/runs/s3-qwen-g2-neither-<date>
# The same for the Gemma arms (s3-gemma-on, and the optional 2x2 arms if they ran).
```

Re-run any g2 cell with fewer than 4 valid trials before the pod is deleted. Only short g2 (search-goal) cells are re-run: e1 runs 3 trials by design and is never re-run. Check `searxng.sh status` first, then run that arm's goal again into a new directory, with the arm's sets (the `sets:` line of its summary) and enough trials to reach 4 valid. Judge the re-run directory with the arm's own.

```bash
caffeinate -i python bench/run.py run --harness labmate --model <model> --goals <goal> --trials <n> \
  --set <each of the arm's sets> --out bench/runs/<arm>-rerun-<date> \
  --server-info bench/.pod/server-info.json --price-per-hour <price>
```

Then delete the pod with `hard_stop.sh --now` (see "The pod").

### S2.5 pod run

S2.5 has one run, measured against S3's Qwen rows, with the harness defaults. Run it from `harness/` while `searxng.sh status` says `ok`. Only Qwen is served, so give `setup.sh` a lock file that holds just the Qwen line of `models.lock`. g2 runs at `search_interval_ms=3000`, as `s3-qwen-g2b-on` did. The code goals don't search, so the setting doesn't affect them. The run took 38 pod minutes and $0.41 on 2026-12-07.

```bash
caffeinate -i python bench/run.py run --harness labmate --model qwen38-27b --goals g1,g3,g4,g5,g2 --trials 5 \
  --set search_interval_ms=3000 --out bench/runs/s25-qwen-on-<date> \
  --server-info bench/.pod/server-info.json --price-per-hour <price>
```

Judge g2 blind as below. With 5 trials, two judges each grade all five, and a third settles any verdict they disagree on.

`create_pod.sh` failed on 2026-12-07: `runpodctl pod create` needs `rest.runpod.io`, which had no DNS record. The legacy `runpodctl get pod` and `remove pod`, which the hard stop uses, still worked through `api.runpod.io`. So the pod was created through RunPod's API instead, and the hard stop was armed the way `create_pod.sh` arms it: `pod.id` written with noclobber, and `hard_stop.sh <id> <minutes>` started in its own session and checked alive. `runpodctl get cloud` shows "Reserved" for every GPU, even ones in stock, so check stock through RunPod's API or console.

### Judging g2 blind

Start at the worktree root, not in `harness/`: the judge brief points at the rubrics by repo-relative path (`harness/bench/rubrics/...`).

```bash
# One blind set per model: answers and evidence under random ids, the map beside the set.
python harness/bench/run.py blind harness/bench/runs/s3-blind-<date>/qwen \
  harness/bench/runs/s3-qwen-on-<date> harness/bench/runs/s3-qwen-g2-rule-only-<date> \
  harness/bench/runs/s3-qwen-g2-guard-only-<date> harness/bench/runs/s3-qwen-g2-neither-<date>
```

Each judge (a model from another family than the one judged, started at the worktree root) gets `harness/bench/rubrics/g2-judge-brief.md`, the blind folder `harness/bench/runs/s3-blind-<date>`, the set `qwen` and its ids. It writes `<judge>-verdicts.json` and `<judge>-notes.md` in the blind folder, and never opens `qwen-map.json`. Record its verdicts with:

```bash
python harness/bench/run.py unblind harness/bench/runs/s3-blind-<date>/<judge>-verdicts.json \
  harness/bench/runs/s3-blind-<date>/qwen-map.json --judge <judge>
```

With several judges (as in S2: two judges split the set, each cross-checks some of the other's, and a third settles disagreements), record the deciding verdicts last: a later verdict for the same trial replaces the earlier one.

### Main effects of the g2 2x2

From `harness/`, the four runs in the order rule on and guard on, rule on and guard off, rule off and guard on, rule off and guard off:

```bash
python bench/run.py effects bench/runs/s3-qwen-on-<date> bench/runs/s3-qwen-g2-rule-only-<date> \
  bench/runs/s3-qwen-g2-guard-only-<date> bench/runs/s3-qwen-g2-neither-<date>
```

It prints the rule and guard main effects and their interaction, for pass rate and for the share of supported claims, each with a bootstrap 95% interval, and leaves out `search_down` trials.

### Plumbing smoke run on Claude

No pod and no API key: `claude-code-haiku` runs headless `claude -p` on the Claude plan, with the CLAUDE* and ANTHROPIC_* environment removed. `smoke-trim` and `smoke-summary` use thresholds low enough to force stage 1 and stage 2 of the context budget. `claude_cli` ignores the summary call's token and thinking limits, so the summary text only shows that the path runs.

```bash
caffeinate -i bash -c 'python bench/run.py matrix bench/plans/smoke.toml --runs-dir <scratch dir> --date <date>'
```

## Results

Each cell is passes out of 5 (3 for e1) with the Wilson 95% interval. Run output (answers, traces, judge notes) stays local in `bench/runs/`, which is gitignored.

| Stage | Model | g1 | g2 | g3 | g4 | g5 | e1 | notes |
|---|---|---|---|---|---|---|---|---|
| S1 | Qwen3.8-27B UD-Q4_K_M | 5/5 [0.57, 1.00] | 0/5 [0.00, 0.43] | 5/5 [0.57, 1.00] | 5/5 [0.57, 1.00] | 5/5 [0.57, 1.00] | not run | 2026-12-05, run `s1-qwen-2026-12-05` at c58c845: llama.cpp b12942, 65,536-token slot, RTX A6000, 19 min. 0 of 168 tool calls failed. g2: every answer leaves some claims uncited (rubric item 2); no source was fabricated. |
| S2, guards on | Qwen3.8-27B UD-Q4_K_M | 3/5 [0.23, 0.88] | 0/5 [0.00, 0.43] | 5/5 [0.57, 1.00] | 5/5 [0.57, 1.00] | 5/5 [0.57, 1.00] | not run | 2026-12-05, run `s2-qwen-on-2026-12-05` at 9e4afd3: llama.cpp b12942, 65,536-token slot, RTX A6000, 29 min. The g1 misses are scope creep (it also fixed the sibling files); no guard was involved. 0 verification refusals, 1 citations refusal. g2 by majority of three blind judges; 2 of 5 failed narrowly. |
| S2, guards off | Gemma 4 26B-A4B UD-Q4_K_XL | 5/5 [0.57, 1.00] | invalid | 5/5 [0.57, 1.00] | 5/5 [0.57, 1.00] | 5/5 [0.57, 1.00] | not run | 2026-12-05, run `s2-gemma-off-2026-12-05` (`guards.enabled=false`, no prompt rule), 14 min. g2 is invalid: the pod's search backend returned nothing (decision 008). |
| S2, guards on | Gemma 4 26B-A4B UD-Q4_K_XL | 5/5 [0.57, 1.00] | invalid | 5/5 [0.57, 1.00] | 5/5 [0.57, 1.00] | 5/5 [0.57, 1.00] | not run | 2026-12-05, run `s2-gemma-on-2026-12-05`, 25 min. 1 verification refusal (g1-t1; it ran its check again and passed). g2 is invalid, as above. |
| S2.5, all on | Qwen3.8-27B UD-Q4_K_M | 5/5 [0.57, 1.00] | 0/5 [0.00, 0.43] | 5/5 [0.57, 1.00] | 5/5 [0.57, 1.00] | 5/5 [0.57, 1.00] | not run | 2026-12-07, run `s25-qwen-on-2026-12-07` at 9df87e3 (S3 plus S2.5, before decision 010's loop-guard fix): llama.cpp b12942, 65,536-token slot, RTX A6000, 35 min. Measured after S3 against S3's Qwen rows; no goal dropped by 2 or more (decision [015](docs/decisions/015-s2-5-app-seams.md), [016](docs/decisions/016-trim-keeps-task-files.md)). g2 on the second search regime, all 5 valid, judged blind by two judges who agreed on every verdict; every fail is rubric item 2. Supported share 0.79 (S3: 0.84). |
| S3, all on | Qwen3.8-27B UD-Q4_K_M | 5/5 [0.57, 1.00] | 1/5 [0.04, 0.62] | 5/5 [0.57, 1.00] | 5/5 [0.57, 1.00] | 5/5 [0.57, 1.00] | 2/3 [0.21, 0.94] | 2026-12-06 at 7a46574: llama.cpp b12942, 65,536-token slot, RTX A6000. Arm `s3-qwen-on-2026-12-06` for g1, g3-g5 and e1; g2 from `s3-qwen-g2b-on-2026-12-06`, on the second search regime (below). g1: 6 scope denials, 0 scope misses. e1: 6 trim passes, no summary; t2 ended `blocked` on the loop guard, which counted re-reads of files a trim had masked (decision [010](docs/decisions/010-context-trim-then-summary.md)). 0 `find_symbol` or `read_symbol` calls. g2 judged blind, majority of three on disputes. |
| S3, S2 config | Qwen3.8-27B UD-Q4_K_M | 4/5 [0.38, 0.96] | not in arm | 5/5 [0.57, 1.00] | 5/5 [0.57, 1.00] | 5/5 [0.57, 1.00] | 0/3 [0.00, 0.56] | 2026-12-06, arm `s3-qwen-s2config-2026-12-06` (`bench/plans/s2-config.sets`), interleaved with `s3-qwen-on`: the same-day S2 baseline. The g1 miss (t1) is scope creep: it fixed all four files. e1: all three trials ended `model_error`; t1 and t2 overflowed the window (65,622 and 66,376 tokens). |
| S3 + loop-guard fix, all on | Qwen3.8-27B UD-Q4_K_M | not in arm | not in arm | not in arm | not in arm | not in arm | 3/6 [0.19, 0.81] | 2026-12-06 to 07 at 8f2ab0e (fix b557c9a), arm `s3fix-qwen-on-2026-12-06`, interleaved with the row below: llama.cpp b12942, 65,536-token slot, NVIDIA L40. 6 of 10 planned trials: a cutoff stopped the run to stay inside the approved cost. Loop guard: 2 nudges, 0 stops. Every trial trimmed (8-16 passes); the summary fired in 4. t4 and t5 used up the 150-call budget re-reading masked files (decision [010](docs/decisions/010-context-trim-then-summary.md)). |
| S3 + loop-guard fix, S2 config | Qwen3.8-27B UD-Q4_K_M | not in arm | not in arm | not in arm | not in arm | not in arm | 2/7 [0.08, 0.64] | Same run, arm `s3fix-qwen-s2config-2026-12-06`. The fix can't change this arm (context off), so it pools with the first run's three: 2/10 [0.06, 0.51]. Errors: 3 context overflows, 2 tool-call JSON parse failures on the server. S3 on vs this: one-sided Fisher p = 0.24 pooled, so no separation. |
| S3.5 (kept files, floor, named stubs), 0.70/0.45 | Qwen3.8-27B UD-Q4_K_M | not in arm | not in arm | not in arm | not in arm | not in arm | 5/6 [0.44, 0.97] | 2026-12-08 at 36629ea, arm `s35-qwen-keep-2026-12-08`, interleaved with the row below: llama.cpp b12942, 65,536-token slot, NVIDIA L40S. Median 21.5 reads (S3: 80.5), 4.5 re-reads after a mask (S3: 34.5), 49.5 tool calls, 2 trim passes, 425 s, 1.09M tokens. No edit with the brief out of view. 1 trial used up the 150-call budget (39 edits). vs S3 on: one-sided Fisher p = 0.27; intervals overlap (decision [016](docs/decisions/016-trim-keeps-task-files.md)). |
| S3.5, band 0.85/0.55 | Qwen3.8-27B UD-Q4_K_M | not in arm | not in arm | not in arm | not in arm | not in arm | 4/6 [0.30, 0.90] | Same run, arm `s35-qwen-keep-band-2026-12-08` (`bench/plans/band-85-55.sets`). Worse than 0.70/0.45 on every churn measure: median 45 reads, 9.5 re-reads after a mask, 141 tool calls, 6 trim passes, 658 s, 3.36M tokens; 2 trials used up the call budget. Defaults stay 0.70/0.45. |
| S3, all on | Gemma 4 26B-A4B UD-Q4_K_XL | 5/5 [0.57, 1.00] | 0/5 [0.00, 0.43] | 5/5 [0.57, 1.00] | 5/5 [0.57, 1.00] | 5/5 [0.57, 1.00] | not run | 2026-12-06, arm `s3-gemma-on-2026-12-06`, 10 min, on the second search regime. 1 failure-marker refusal (g1-t1, a true catch; decision [011](docs/decisions/011-failure-text-blocks-verification.md)). g2: its answers cited search-result redirect URLs (`http://go/v1/...`) without fetching them, and one cited nothing; the URLs resolve nowhere, so the judges failed rubric item 4. Supported share 0.52. |

S2's g2 2x2 on Qwen: prompt rule + guard 0/5 (the S2 Qwen row), prompt rule only 0/5, guard only and neither invalid (search was down). See decisions [007](docs/decisions/007-citations-prompt-rule-and-guard.md) and [008](docs/decisions/008-s2-measurement-arms.md).

S3's g2 2x2 on Qwen ran under two search regimes (decision [013](docs/decisions/013-only-the-model-on-the-pod.md)):

- **First regime** (SearXNG's default engines; arms `s3-qwen-on`, `s3-qwen-g2-rule-only`, `s3-qwen-g2-guard-only` and `s3-qwen-g2-neither`): DuckDuckGo and Google CSE stopped answering after about two g2 blocks. The canary marked the remaining trials `search_down`, and `s3-qwen-on` t3 and `s3-qwen-g2-neither` t3 ran with search failures, so they are invalid (`summarize` still counts both in n). The 8 valid trials, t1 and t2 of each arm, are reported as a separate batch: 0/8 passes. Supported claims per answer: rule and guard on 8/13 and 14/15, rule only 12/16 and 17/20, guard only 14/20 and 16/20, neither 11/18 and 3/14.
- **Second regime** (bing and brave, searches 3 s apart with `search_interval_ms=3000`; arms `s3-qwen-g2b-*`, 5 trials per cell, seed 1, interleaved): all 20 trials valid. This is S3's g2 2x2, judged blind, majority of three on disputes:

| Cell | Arm | Pass | Supported share (mean) |
|---|---|---|---|
| rule on, guard on | `s3-qwen-g2b-on` | 1/5 [0.04, 0.62] | 0.84 |
| rule on, guard off | `s3-qwen-g2b-rule-only` | 1/5 [0.04, 0.62] | 0.69 |
| rule off, guard on | `s3-qwen-g2b-guard-only` | 2/5 [0.12, 0.77] | 0.73 |
| rule off, guard off | `s3-qwen-g2b-neither` | 0/5 [0.00, 0.43] | 0.71 |

`run.py effects` (bootstrap 95%, 2,000 resamples, seed 0): pass rate rule +0.00 [-0.30, +0.30], guard +0.20 [-0.10, +0.50], interaction -0.40 [-1.00, +0.20]; supported share rule +0.04 [-0.20, +0.29], guard +0.08 [-0.16, +0.33], interaction +0.12 [-0.34, +0.65]. No main effect separates from zero at n=5. These are the first g2 passes in any stage. Gemma's g2 also ran on the second regime; its optional 2x2 was not run (decision [014](docs/decisions/014-s3-measurement-arms.md)).

A difference is claimed only where the intervals separate.

## Links

- Design: [docs/superpowers/specs/2026-12-04-rust-harness-design.md](../docs/superpowers/specs/2026-12-04-rust-harness-design.md)
- Plans: [S0 and S1](../docs/superpowers/plans/2026-12-04-rust-harness-s0-s1.md), [S2](../docs/superpowers/plans/2026-12-05-rust-harness-s2.md), [S3](../docs/superpowers/plans/2026-12-06-rust-harness-s3.md), [S2.5](../docs/superpowers/plans/2026-12-06-rust-harness-s2-5.md)
- Decisions: `docs/decisions/` ([001](docs/decisions/001-rewrite-from-scratch.md), [002](docs/decisions/002-rust-over-typescript.md), [003](docs/decisions/003-native-json-tools.md), [004](docs/decisions/004-thinking-budget-on-every-request.md), [005](docs/decisions/005-claude-for-plumbing-tests.md), [006](docs/decisions/006-what-counts-as-verified.md), [007](docs/decisions/007-citations-prompt-rule-and-guard.md), [008](docs/decisions/008-s2-measurement-arms.md), [009](docs/decisions/009-pod-side-backstop.md), [010](docs/decisions/010-context-trim-then-summary.md), [011](docs/decisions/011-failure-text-blocks-verification.md), [012](docs/decisions/012-edit-time-scope-check.md), [013](docs/decisions/013-only-the-model-on-the-pod.md), [014](docs/decisions/014-s3-measurement-arms.md), [015](docs/decisions/015-s2-5-app-seams.md), [016](docs/decisions/016-trim-keeps-task-files.md))
