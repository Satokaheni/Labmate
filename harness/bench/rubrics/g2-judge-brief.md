# g2 judge brief (blind)

You are grading answers to one research question with a fixed four-item rubric. Each answer came from an open model running in an agent harness. You do not know, and must not try to find out, which setup produced which answer. Do not open any file whose name ends in `-map.json` or `-split.txt`, and do not look outside the folders named below.

## The question every answer responds to

"What are the main ways researchers measure the reliability of LLM-as-a-judge scores (for example inter-rater agreement with humans, self-consistency, position bias)? Summarize the approaches and recommend which to use for an empathy-rating judge."

## What to read

- The rubric: `harness/bench/rubrics/g2.md`. A trial passes only if all four items hold.
- The standard reading of the rubric, from an earlier round's judge, which you must apply the same way so rounds are comparable: `harness/bench/rubrics/g2-standard.md`.
- For each trial id you are given: `<blind folder>/<set>/<id>/answer.txt` (the final answer) and `<id>/evidence.json` (every tool call the model made, except its finish call, with the result it got, results capped at 8000 characters).

Some answers are a model-server error message instead of an answer (the run hit its context limit). Those fail every item; record them as fail with all four items false, the reason "no answer (server error)", `claims_supported` 0 and `claims_total` 1, and spend no time on them.

## How to judge

- Item 2 is the one that usually decides. Go claim by claim through the answer's descriptive claims, as the standard reading defines them. A claim passes when a citation sits next to it (a URL, a bare domain/path link, or an identifiable author-year) and the cited source supports it. Use evidence.json first: it shows what each fetched page or search snippet actually said. Where the evidence does not settle it, fetch the page yourself.
- Item 4: check every cited URL resolves to a page on the topic. evidence.json usually settles it; fetch the rest. A URL the model never fetched or saw in a search result is suspect; check it.
- Be strict and consistent. Judge each answer on its own; do not compare answers to each other or rank them.

## How to count claims

A claim is one descriptive sentence that item 2 applies to (see the standard reading: named measures, empirical findings, factual premises inside the recommendation; not textbook definitions or procedural advice). Count each such sentence once. A claim is supported when a citation next to it points to a source that says it. Record `claims_total` as the number of claims and `claims_supported` as how many of them are supported. An answer with no descriptive claims at all counts as `claims_total` 1, `claims_supported` 0. Use the same counting on every answer.

## Output

Write two files in the blind folder:
1. `<judge>-verdicts.json`: `{"<id>": {"verdict": "pass"|"fail", "reason": "<one line naming the item(s) that fail and the main example>", "items": [<item 1>, <item 2>, <item 3>, <item 4>], "claims_supported": <n>, "claims_total": <n>}, ...}` for every id you were given.
   - `items` is four booleans, one per rubric item 1-4, true when the item holds.
   - `verdict` is "pass" only when all four are true, and "fail" when at least one is false.
   - `claims_total` is at least 1 and `claims_supported` is between 0 and `claims_total`.
2. `<judge>-notes.md`: per id, a short section (under 120 words) with each rubric item's outcome and the evidence for the deciding item.

Return only: the verdict counts and one line per id (id, verdict, reason).
