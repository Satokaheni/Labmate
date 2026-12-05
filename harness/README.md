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

`--harness labmate` uses `harness/target/release/labmate` and `--config harness/config`. Point `--harness-config DIR` at another config directory. Runs marked `--plumbing` check the wiring only and never go in the table below.

## Results

The first run is pending. No numbers yet.

| Stage | Model | g1 | g2 | g3 | g4 | g5 | e1 | notes |
|---|---|---|---|---|---|---|---|---|

A difference is claimed only where the intervals separate.

## Links

- Design: [docs/superpowers/specs/2026-12-04-rust-harness-design.md](../docs/superpowers/specs/2026-12-04-rust-harness-design.md)
- Plan (S0 and S1): [docs/superpowers/plans/2026-12-04-rust-harness-s0-s1.md](../docs/superpowers/plans/2026-12-04-rust-harness-s0-s1.md)
- Decisions: `docs/decisions/` ([001](docs/decisions/001-rewrite-from-scratch.md), [002](docs/decisions/002-rust-over-typescript.md), [003](docs/decisions/003-native-json-tools.md), [004](docs/decisions/004-thinking-budget-on-every-request.md), [005](docs/decisions/005-claude-for-plumbing-tests.md))
