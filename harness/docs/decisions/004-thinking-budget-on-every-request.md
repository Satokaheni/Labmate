# 004: Thinking budget on every request

Date: 2026-12-04

## Question

Send a thinking budget with every model request, or leave it to the server default?

## Options

- **Send a budget on every request.** On llama.cpp an unset budget means unlimited thinking. Cost: a budget that is too small cuts reasoning short.
- **Leave it unset.** Simpler requests, but a hang risk.

## Pick

Send it on every request, Claude's call, based on a measurement. On 2026-12-04 Labmate's old `test-gen` skill sent no budget and timed out at 135 s in every Qwen trial of the factorial goal.

## Measurement

None yet in the new harness. The evidence above is from the old harness.
