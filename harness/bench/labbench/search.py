"""SearXNG health check: is search actually returning results before a search trial runs."""

from __future__ import annotations

import json
import time
import tomllib
import urllib.parse
import urllib.request
from pathlib import Path

DEFAULT_SEARXNG_URL = "http://127.0.0.1:18080"  # the harness's own default (lm-core config)


def _results(url: str, query: str, timeout_s: float) -> int:
    """Number of results SearXNG returns for `query`; raises on any transport or parse error."""
    full = f"{url.rstrip('/')}/search?q={urllib.parse.quote(query)}&format=json"
    with urllib.request.urlopen(full, timeout=timeout_s) as resp:  # noqa: S310
        body = json.loads(resp.read())
    return len(body.get("results") or [])


def canary(
    url: str,
    query: str = "wikipedia",
    attempts: int = 3,
    wait_s: float = 30.0,
    timeout_s: float = 15.0,
) -> dict:
    """Query SearXNG up to `attempts` times, `wait_s` apart; ok once a query has results."""
    error: str | None = None
    results = 0
    used = 0
    for i in range(attempts):
        if i:
            time.sleep(wait_s)
        used = i + 1
        try:
            results = _results(url, query, timeout_s)
        except Exception as e:  # noqa: BLE001 - any failure means search is not healthy
            results = 0
            error = f"{type(e).__name__}: {e}"
        else:
            if results > 0:
                return {"ok": True, "attempts": used, "results": results, "error": None}
            error = "no results"
    return {"ok": False, "attempts": used, "results": results, "error": error}


def searxng_url(config_dir: Path, sets: list[str]) -> str:
    """The harness config's `searxng_url`, with any `searxng_url=` override from `sets`."""
    config = tomllib.loads((Path(config_dir) / "harness.toml").read_text())
    url = config.get("searxng_url", DEFAULT_SEARXNG_URL)
    for item in sets:
        key, _, value = item.partition("=")
        if key.strip() == "searxng_url":
            url = tomllib.loads("v = " + value.strip())["v"]
    return url
