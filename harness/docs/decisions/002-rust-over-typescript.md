# 002: Rust over TypeScript

Date: 2026-12-04

## Question

Which language for the new harness?

## Options

- **Rust:** single-binary install; strong process control for long jobs; one core for the later CLI and Tauri app; resume value. Costs: slower iteration and a thinner AI-library ecosystem. Mitigated by keeping experiments in config.
- **TypeScript:** continues the old harness's language and has the richer AI-library ecosystem. Costs, as recorded in the design: no single-binary install and weaker process control for long jobs.
- **Python** (the old backend) was mentioned and not chosen.

## Pick

Rust, by Zach. He asked "What are the downsides of each with a lot of harnesses being written in both", then said "Ok lets do rust".

## Measurement

None yet.
