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

Flags of `labmate run`: `--workspace`, `--model`, `--config`, `--store`, `--json`. With `--json` it prints one JSON object (status, answer, call counts, token usage).

## Config

Config lives in `harness/config/` (override with `--config` or `$LABMATE_CONFIG`):

- `harness.toml`: iteration and time limits, tool list, default model, path of the system prompt.
- `models.toml`: one table per model (endpoint, context window, token limits, samplers, thinking budget). Model-specific settings live here, not in code.
- `prompts/`: the system prompt.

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

`--harness labmate` uses `harness/target/release/labmate` and `--config harness/config`. Point `--harness-config DIR` at another config directory. Runs marked `--plumbing` check the wiring only and never go in the table below; a model whose provider is `claude_cli` is always tagged that way. `--model` is required with `--harness labmate`. The runner gives each trial `--deadline-s (cap - 20)` so the harness ends "blocked: deadline" before the runner's cap kills it, stops after 3 consecutive `model_error` trials, and aborts on the first trial that exits 2. Each run directory holds a copy of the config, the git state and, for labmate, the binary's sha256 (`meta.json`).

### Pod billing safety

`bench/pod/create_pod.sh <hours>` arms `hard_stop.sh` in its own session and checks it is alive; if it is not, the pod is deleted at once. The hard stop retries removal with backoff (30 s, 60 s, 120 s, then every 120 s, 30 min at most) and fires a macOS notification if the pod is still there. For a pod-side backstop, run `BACKSTOP_MINUTES=<hours*60+15> bash setup.sh` on the pod (create_pod.sh prints the number).

## Results

Each cell is passes out of 5 with the Wilson 95% interval. Run output (answers, traces, judge notes) stays local in `bench/runs/`, which is gitignored.

| Stage | Model | g1 | g2 | g3 | g4 | g5 | e1 | notes |
|---|---|---|---|---|---|---|---|---|
| S1 | Qwen3.8-27B UD-Q4_K_M | 5/5 [0.57, 1.00] | 0/5 [0.00, 0.43] | 5/5 [0.57, 1.00] | 5/5 [0.57, 1.00] | 5/5 [0.57, 1.00] | not run | 2026-12-05, run `s1-qwen-2026-12-05` at c58c845: llama.cpp b12942, 65,536-token slot, RTX A6000, 19 min. 0 of 168 tool calls failed. g2: every answer leaves some claims uncited (rubric item 2); no source was fabricated. |

A difference is claimed only where the intervals separate.

## Links

- Design: [docs/superpowers/specs/2026-12-04-rust-harness-design.md](../docs/superpowers/specs/2026-12-04-rust-harness-design.md)
- Plan (S0 and S1): [docs/superpowers/plans/2026-12-04-rust-harness-s0-s1.md](../docs/superpowers/plans/2026-12-04-rust-harness-s0-s1.md)
- Decisions: `docs/decisions/` ([001](docs/decisions/001-rewrite-from-scratch.md), [002](docs/decisions/002-rust-over-typescript.md), [003](docs/decisions/003-native-json-tools.md), [004](docs/decisions/004-thinking-budget-on-every-request.md), [005](docs/decisions/005-claude-for-plumbing-tests.md))
