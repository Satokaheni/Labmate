# Labmate harness

A new agent harness for Labmate, written in Rust. It runs one goal against a model behind an OpenAI-compatible server, using tools for files, search, shell and the web. It records every run in a SQLite event store. It is built in stages, and each stage is measured on a fixed benchmark before it is kept.

The old Python/TypeScript harness is untouched and is not part of this benchmark.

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

- `harness.toml`: iteration and time limits, tool list, default model, path of the system prompt.
- `models.toml`: one table per model (endpoint, context window, token limits, samplers, thinking budget). Model-specific settings live here, not in code.
- `prompts/`: the system prompt, and the optional rule files listed in `prompt_rules` (default: `prompts/cite_sources.md`).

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
| verification | `guards.verification` | After a code edit, `finish` is refused until a passing `run_tests`, or a `shell` command that runs a test runner, or an interpreter on a command naming an edited file, exiting 0, has happened since the last edit. A `shell` run counts only when its exit code is the runner's: the runner or interpreter is the first word of an `&&`-segment of the command's last statement, with no `|`, `||` or background `&` after it. A line ending in `&&`, `||` or `|` continues onto the next line, and `#` comments are ignored. After `max_refusals` refusals, the next unverified `finish` ends the run as `blocked`; the model's answer is kept in the result but marked "not verified". |
| deliverable | `guards.deliverable` | If the goal names a file to produce and it is missing or empty, `finish` is refused once. |
| research | `guards.research` | On a research goal, `finish` is refused once if no source was fetched. `guards.research_patterns` lists the regexes that mark a goal as research. |
| citations | `guards.citations` | On any run that fetched or saw a URL with a path (research or not), `finish` is refused once if it cites fewer than 2 URLs the run fetched or saw. Bare `domain.tld/path` links count; arXiv ids do not. |
| loop detection | `guards.loop_detection` | The `loop_repeat`-th identical call (default 3) gets a nudge; the next one ends the run as `blocked`. Identical means the same tool, arguments and result; for tools other than `write_file`/`edit_file` it also means no successful `write_file`/`edit_file` happened in between, so the same failing `run_tests` after a new edit is progress. Repeating the identical edit itself still counts as a loop. |

Other keys: `guards.max_refusals` (default 2). The citation prompt rule has its own switch: remove `prompts/cite_sources.md` from `prompt_rules` (`--set 'prompt_rules=[]'`).

### `run_tests`

A tool that runs the project's tests (pytest, or `cargo test` for Rust) and returns pass/fail/skip counts plus the first failures with `file:line`. It is in the default `tools` list. Prefer it over `shell` for running tests.

## Benchmark

`bench/` runs the same goals against any harness and any model.

- g1: fix a bug in `ab_buggy.py`.
- g2: research question (needs SearXNG, so pod only; judged by hand).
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

## Results

Each cell is passes out of 5 with the Wilson 95% interval. Run output (answers, traces, judge notes) stays local in `bench/runs/`, which is gitignored.

| Stage | Model | g1 | g2 | g3 | g4 | g5 | e1 | notes |
|---|---|---|---|---|---|---|---|---|
| S1 | Qwen3.8-27B UD-Q4_K_M | 5/5 [0.57, 1.00] | 0/5 [0.00, 0.43] | 5/5 [0.57, 1.00] | 5/5 [0.57, 1.00] | 5/5 [0.57, 1.00] | not run | 2026-12-05, run `s1-qwen-2026-12-05` at c58c845: llama.cpp b12942, 65,536-token slot, RTX A6000, 19 min. 0 of 168 tool calls failed. g2: every answer leaves some claims uncited (rubric item 2); no source was fabricated. |
| S2, guards on | Qwen3.8-27B UD-Q4_K_M | 3/5 [0.23, 0.88] | 0/5 [0.00, 0.43] | 5/5 [0.57, 1.00] | 5/5 [0.57, 1.00] | 5/5 [0.57, 1.00] | not run | 2026-12-05, run `s2-qwen-on-2026-12-05` at 9e4afd3: llama.cpp b12942, 65,536-token slot, RTX A6000, 29 min. The g1 misses are scope creep (it also fixed the sibling files); no guard was involved. 0 verification refusals, 1 citations refusal. g2 by majority of three blind judges; 2 of 5 failed narrowly. |
| S2, guards off | Gemma 4 26B-A4B UD-Q4_K_XL | 5/5 [0.57, 1.00] | invalid | 5/5 [0.57, 1.00] | 5/5 [0.57, 1.00] | 5/5 [0.57, 1.00] | not run | 2026-12-05, run `s2-gemma-off-2026-12-05` (`guards.enabled=false`, no prompt rule), 14 min. g2 is invalid: the pod's search backend returned nothing (decision 008). |
| S2, guards on | Gemma 4 26B-A4B UD-Q4_K_XL | 5/5 [0.57, 1.00] | invalid | 5/5 [0.57, 1.00] | 5/5 [0.57, 1.00] | 5/5 [0.57, 1.00] | not run | 2026-12-05, run `s2-gemma-on-2026-12-05`, 25 min. 1 verification refusal (g1-t1; it ran its check again and passed). g2 is invalid, as above. |

S2's g2 2x2 on Qwen: prompt rule + guard 0/5 (the S2 Qwen row), prompt rule only 0/5, guard only and neither invalid (search was down). See decisions [007](docs/decisions/007-citations-prompt-rule-and-guard.md) and [008](docs/decisions/008-s2-measurement-arms.md).

A difference is claimed only where the intervals separate.

## Links

- Design: [docs/superpowers/specs/2026-12-04-rust-harness-design.md](../docs/superpowers/specs/2026-12-04-rust-harness-design.md)
- Plan (S0 and S1): [docs/superpowers/plans/2026-12-04-rust-harness-s0-s1.md](../docs/superpowers/plans/2026-12-04-rust-harness-s0-s1.md)
- Decisions: `docs/decisions/` ([001](docs/decisions/001-rewrite-from-scratch.md), [002](docs/decisions/002-rust-over-typescript.md), [003](docs/decisions/003-native-json-tools.md), [004](docs/decisions/004-thinking-budget-on-every-request.md), [005](docs/decisions/005-claude-for-plumbing-tests.md), [006](docs/decisions/006-what-counts-as-verified.md), [007](docs/decisions/007-citations-prompt-rule-and-guard.md), [008](docs/decisions/008-s2-measurement-arms.md), [009](docs/decisions/009-pod-side-backstop.md))
