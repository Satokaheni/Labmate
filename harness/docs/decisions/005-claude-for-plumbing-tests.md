# 005: Headless Claude Code for plumbing tests

Date: 2026-12-04

## Question

What model do we use to test the harness's plumbing (the run loop, the store, the benchmark runner) without renting a GPU or spending API money?

## Options

- **Claude API:** pay per token.
- **Headless Claude Code (`claude -p`)** on Zach's existing plan: no extra cost.
- **A local or pod model:** realistic, but needs a running server.

## Pick

Headless Claude Code, by Zach. His words: "Not the Claude API I mean headless claude that I already pay for".

Rules:
- These runs are plumbing checks only. They never enter the benchmark table.

Known gaps:
- No output cap.
- Tool calls go through a JSON schema instead of native tool calling.
- The desktop app's environment is scrubbed: every `CLAUDE*` variable plus `ANTHROPIC_BASE_URL`.
- The stand-alone CLI login must be current.
- Zach's global `CLAUDE.md` may still reach the model: `--setting-sources ""` doesn't stop CLAUDE.md discovery, only `--bare` does, and `--bare` needs an API key.

## Measurement

None yet.
