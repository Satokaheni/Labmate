# 013: Only the model runs on the pod

Date: 2026-12-06

## Question

In S2, the pod's SearXNG stopped returning results about 40 minutes in, probably because its upstream engines rate-limited the pod's data-centre IP. `web_search` reported it as a plain "no results", so neither the model nor the bench noticed, and four g2 cells measured the outage instead of the model (decision 008). Where should search, and everything else, run in S3?

## Options

- **Keep SearXNG on the pod,** with backend failures reported as errors and a health check before each search trial.
- **Move SearXNG to the Mac** (a home IP). The harness, the bench and `web_fetch` already run there; only model calls go to the pod.
- **Something else:** a query cache, other or API-backed engines, or a hosted search API, which needs an account and key that only Zach can create.

## What the three harnesses do

The harness study: Sonnet 5.5 read the DeepSeek harness and prime-agent, and a docs reader covered Claude Code from its public docs.

- **All three pay a vendor for search,** so none meets the IP problem: DeepSeek's own hosted search (`web/web-deepseek-api`, `web/web-search-deepseek`), Serper or You.com in prime-agent (`skills/websearch/SKILL.md`), and Anthropic's server-side backend in Claude Code (https://code.claude.com/docs/en/tools-reference.md).
- **A failure is not an empty result:**
  - DeepSeek throws an error with a code and the HTTP status on a provider failure (`web/web-deepseek-api/src/transport.ts:160-185`), and renders "No results found." only for a real empty result (`web/tool-web/src/search.ts:103`);
  - prime-agent returns an HTTP error as an error string, distinct from its "No results returned" (`skills/websearch/src/websearch/websearch.py`);
  - Claude Code retries overloads with backoff and returns an error result when a call still fails.
- **Rate limiting:** DeepSeek keeps a client-side sliding window of 5 requests per second (`web/web-deepseek-api/src/search.ts:22, 119-135`). No harness caches search results, and the study found no health check in any of them (the prime-agent report is silent on one).

## Pick

"Nothing is run on s3 everything should be local with the model being on runpod unless running stuff on the runpod is easier than local", by Zach, 2026-12-06. The pod serves only the model. The harness, the bench, SearXNG, e1's cargo builds and judging run on the Mac.

The controller's pick was to keep SearXNG on the pod (with error reporting and a canary) before the harness study, and to move it to the Mac after it, with a hosted search API as the fallback if the home IP gets limited too.

The first independent view (Fable 5.2, before the study, blind to the controller's pick) moved SearXNG to the Mac:
- `web_fetch` already leaves from the Mac, so search is the only piece on the data-centre IP;
- a Mac install outlives the pod, so an outage can be diagnosed afterwards;
- keep the error reporting and the health check, and add API-backed engines (arXiv, Semantic Scholar);
- no query cache, because it makes trials depend on each other.

Its counter-argument: a home IP can be rate-limited too, by 100 or more queries in an hour.

The second independent view (Opus 5.5, after the study, also blind) also moved it to the Mac, adding:
- DeepSeek's client-side rate limit, set slower;
- one retry with backoff, as Claude Code does;
- a cache of successful queries;
- a trial whose search fails after its health check passed is invalid, and is re-run at the end of its block.

Its counter-argument: a new install, the Mac must stay awake through the run, and the home IP could start getting CAPTCHAs.

The views disagreed on the cache, and S3 has none, so trials stay independent. Automatic re-runs are parked too: a trial whose search fails partway is flagged and left out of the counts, and a cell with fewer than 4 valid trials is re-run by hand.

Built:
- **Task 15:** `bench/search/searxng.sh install|start|stop|status` runs SearXNG at the commit in `searxng.lock`, under `$LABMATE_BENCH_DIR/searxng`, bound to 127.0.0.1:8888 with JSON on and the limiter off. `harness.toml`'s `searxng_url` is `http://127.0.0.1:8888`. Zach approved the download, and it was installed on 2026-12-06 (160 MB). On the pod, `setup.sh` no longer installs SearXNG, and `tunnel.sh` forwards only the model's port (18000).
- **Task 2** (a bug fix, not switchable): `web_search` treats no results with an unresponsive engine, an HTTP 429 or 5xx, or a connection error as a backend failure. It retries once after `search_retry_ms` (5 s), then returns an error naming the cause. Requests are spaced by `search_interval_ms` (1 s): DeepSeek's sliding window, set slower.
- **Task 10:** the bench runs a canary query before each search trial. A trial that fails it is recorded as `search_down`, never runs, and is left out of every count. Each trial records its `searches` and `search_failures`, and `meta.json` records the SearXNG commit and a canary at the start of the run.
- **Task 14:** e1's cargo builds run on the Mac, in the engine copy's own `target` folder.
- The README wraps each matrix run in `caffeinate -i`, so the Mac stays awake.

## Measurement

S3 run, 2026-12-06, with SearXNG on the Mac (commit fb4f595) and the pod serving only the model.

- **The home IP was limited too.** The install's settings left SearXNG's defaults, in which only two real web engines are on: duckduckgo and google cse. After about two g2 blocks (around 14:58 CST), DuckDuckGo served CAPTCHAs ("Suspended: access denied") and Google CSE said "too many requests". Queries returned 0 results.
- **The bench saw it, as built:**
  - the canary marked the remaining first-regime g2 trials `search_down` (10 across the four arms), and they never ran;
  - two trials that did run had backend failures, which `web_search` reported as errors: `s3-qwen-on` t3 (7 failures; it ended `blocked`) and `s3-qwen-g2-neither` t3 (1). Both are invalid;
  - that left 2 valid trials (t1, t2) per first-regime arm, reported as a separate batch: 0/8 passes (README).
- **The second regime.** The controller changed the engines in the Mac install's `settings.yml`, with the pod still serving: duckduckgo and google cse off; brave, bing, mojeek, startpage and wikipedia on. Only bing and brave registered as general engines, and they returned 31 results for a g2-style query. With searches 3 s apart (`search_interval_ms=3000` in each arm's sets; `harness.toml` still ships 1,000 ms), the whole Qwen g2 2x2 ran again as `s3-qwen-g2b-*`: all 20 trials valid, 0 search failures, 0 `search_down`. Gemma's g2 ran on the same regime, all 5 valid. An independent view (Sonnet) recommended the same: treat the new engine set as the g2 regime and report t1-t2 separately.
- **Gemma's redirect URLs.** Gemma's g2 answers cited the search results' URLs without fetching them, and one cited no sources at all. On the second regime those URLs are redirect tokens of the form `http://go/v1/...`, which resolve nowhere (some were also spliced or mangled), so the judges failed rubric item 4 (no fabricated citation). This is partly a search-backend artifact: the URLs were not invented. Gemma's g2 went 0/5, supported share 0.52.
- **Reproducibility:** `bench/search/searxng.sh install` now writes the same engine block.

Reading: the home IP got limited too, as the first view's counter-argument foresaw. What the move bought is that the outage was seen, not scored: the canary and the error reporting kept it out of the counts, unlike S2's, and the fix needed no pod access.

**Follow-up:** `summarize` and `effects` flag search-failed trials but still count them in n (`s3-qwen-on`'s first-regime g2 reads 0/3, 2 valid). Leaving them out stays a follow-up.
