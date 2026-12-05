# 003: Native JSON tool calls

Date: 2026-12-04

## Question

How does the model invoke tools: native JSON tool calls, or code written as actions?

## Options

- **Native JSON tool calls** through the OpenAI-compatible `tools` field. llama.cpp chat templates are trained for this format, so the server parses calls for us. Cost: one call per model turn.
- **Code-as-actions:** the model writes a code block that runs several steps at once. Fewer turns, but it needs a sandbox and the templates are not trained for it.

## Pick

Native JSON tool calls, Claude's call (not confirmed by Zach). Code-as-actions is a planned S6 experiment.

## Measurement

None yet.
