# 002: Rust over TypeScript

Date: 2026-12-04

## Question

Which language for the new harness?

## Options

- **Rust.**
  - Benefits: single-binary install; strong process control for long jobs; one core for the later CLI and Tauri app; resume value.
  - Costs:
    - Slower iteration: compile times and borrow-checker friction with async shared state and cancellation.
    - A thinner AI-library ecosystem: OpenAI-compatible clients and the MCP SDK are younger, so more is hand-written.
    - Strict about messy model JSON: malformed tool arguments must be handled deliberately.
    - Harder plugins: anything in another language is a separate process or MCP server.
    - Harder for small models to edit: more compile-fix rounds.
- **TypeScript.**
  - Benefits: faster iteration; the richer AI-library ecosystem.
  - Costs:
    - Needs Node or Bun installed, or a bundled binary of about 50-100 MB.
    - Weak Windows process-tree control (killing trees, signals, long-running child jobs), which matters for training runs and builds.
    - Types are compile-time only, so model output still needs runtime checks (for example zod).
    - npm supply-chain risk.
    - Single-threaded: heavy parsing blocks the loop unless moved to workers.
    - Less distinctive on a resume, since most harnesses use it.
    - No shared core with a later Rust CLI or Tauri app's backend.
- **Python** (the old backend) was mentioned and not chosen.

Summary given to Zach: TypeScript wins on iteration speed; Rust wins on install, process control and the resume. With Claude building it, Rust's slower iteration costs less, and most experiments live in config files so they don't need rebuilds (the design records this mitigation).

## Pick

Rust, by Zach. He asked "What are the downsides of each with a lot of harnesses being written in both", then said "Ok lets do rust".

## Measurement

None yet.
