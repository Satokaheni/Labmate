# 001: Rewrite the harness from scratch

Date: 2026-12-04

## Question

Improve the old Labmate harness, fork an existing one, or build a new one?

## Options

| | What | Trade-off |
|---|---|---|
| A | New harness, built in measured stages; the old one left as it is | Most building; no controlled old-vs-new comparison |
| B | Fix the old harness in place | Fastest to better scores; teaches patching more than design; keeps the old complexity |
| C | Fork prime-agent or the DeepSeek harness | Features on day one; alpha code that fits a 27B model poorly; learning someone else's design |

## Pick

A, by Zach. His words: "Lets do a new harness from scratch that way we can make it in rust or continue typescript". Earlier he said: "I think my first pass on the design probably wasn't that great so I'm open to making any changes needed to improve on the harness".

## Measurement

None yet.
