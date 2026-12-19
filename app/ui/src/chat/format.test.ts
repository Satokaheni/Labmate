import { describe, expect, it } from 'vitest';
import { formatSeconds, formatTokens, guardWords, thinkExcerpt, toolCount, toolLabel } from './format';
import { safeHref } from './links';

describe('formatSeconds', () => {
  it('reads seconds, then minutes and seconds', () => {
    expect(formatSeconds(41)).toBe('41s');
    expect(formatSeconds(125)).toBe('2m 5s');
    expect(formatSeconds(603.4)).toBe('10m 3s');
  });
  it('says under a second as such', () => {
    expect(formatSeconds(0.4)).toBe('<1s');
  });
});

describe('formatTokens', () => {
  it('shows thousands with one decimal and keeps smaller numbers as they are', () => {
    expect(formatTokens(18200)).toBe('18.2k');
    expect(formatTokens(950)).toBe('950');
  });
});

describe('toolCount', () => {
  it('says call in the singular for one', () => {
    expect(toolCount(1)).toBe('1 tool call');
    expect(toolCount(5)).toBe('5 tool calls');
  });
});

describe('guardWords', () => {
  it('says what a refused finish is in words', () => {
    expect(guardWords('verification', 'refuse')).toBe('Finish sent back by the verification guard');
    expect(guardWords('citations', 'block')).toBe('Finish sent back by the citations guard');
  });
  it('says what a refused edit is', () => {
    expect(guardWords('scope', 'deny')).toBe('Edit refused by the scope guard');
  });
  it('says a repeat was noticed, and when it stopped the run', () => {
    expect(guardWords('loop', 'nudge')).toBe('Repeated calls noticed');
    expect(guardWords('loop', 'stop')).toBe('Stopped for repeating the same call');
  });
});

describe('safeHref', () => {
  it('lets http and https addresses through, and nothing else', () => {
    expect(safeHref('https://example.com/a')).toBe('https://example.com/a');
    expect(safeHref('http://example.com')).toBe('http://example.com');
    expect(safeHref('javascript:alert(1)')).toBeNull();
    expect(safeHref('file:///etc/passwd')).toBeNull();
    expect(safeHref('mailto:a@example.com')).toBeNull();
  });
});

describe('toolLabel', () => {
  const call = (name: string, label: string, detail = '') => ({ id: 'c', name, label, detail, added: null, removed: null, arguments: '{}' });
  const none = { exit_code: null, timed_out: false, tests_total: null, tests_failed: null, results: null };

  it('says what a running call is doing, never what it did', () => {
    expect(toolLabel(call('read_file', 'Read'), 'running', none)).toBe('Reading');
    expect(toolLabel(call('edit_file', 'Edited'), 'drafting', none)).toBe('Editing');
    expect(toolLabel(call('write_file', 'Wrote'), 'waiting', none)).toBe('Writing');
    expect(toolLabel(call('list_dir', 'Listed'), 'running', none)).toBe('Listing');
    expect(toolLabel(call('web_search', 'Searched the web'), 'running', none)).toBe('Searching the web');
    expect(toolLabel(call('web_fetch', 'Fetched'), 'running', none)).toBe('Fetching');
  });

  it('keeps the shell and test labels as they are when done', () => {
    expect(toolLabel(call('shell', 'Ran', 'cargo test'), 'running', none)).toBe('Running');
    expect(toolLabel(call('run_tests', 'Ran tests'), 'running', none)).toBe('Running tests');
    expect(toolLabel(call('shell', 'Ran', 'cargo test'), 'ok', none)).toBe('Ran');
    expect(toolLabel(call('run_tests', 'Ran tests'), 'ok', none)).toBe('Ran tests');
  });

  it('says what failed to happen for a failed call', () => {
    expect(toolLabel(call('read_file', 'Read'), 'error', none)).toBe("Couldn't read");
    expect(toolLabel(call('write_file', 'Wrote'), 'error', none)).toBe("Couldn't write");
    expect(toolLabel(call('edit_file', 'Edited'), 'error', none)).toBe("Couldn't edit");
    expect(toolLabel(call('list_dir', 'Listed'), 'error', none)).toBe("Couldn't list");
  });

  it('says a shell that ran and exited non-zero by its exit code', () => {
    const exit = { ...none, exit_code: 1 };
    expect(toolLabel(call('shell', 'Ran', 'python3 x.py'), 'error', exit)).toBe('Ran · exit 1');
  });

  it('keeps Ran tests for a failed test run that has counts', () => {
    const counts = { ...none, tests_total: 6, tests_failed: 2 };
    expect(toolLabel(call('run_tests', 'Ran tests'), 'error', counts)).toBe('Ran tests');
  });

  it("says didn't run for a shell that never produced an exit code or counts", () => {
    expect(toolLabel(call('shell', 'Ran', 'cargo test'), 'error', none)).toBe("Didn't run");
  });

  it('keeps the waiting form for a call that never ran', () => {
    expect(toolLabel(call('read_file', 'Read'), 'skipped', none)).toBe('Reading');
    expect(toolLabel(call('shell', 'Ran', 'x'), 'unfinished', none)).toBe('Running');
  });

  it('keeps a tool with no verbs of its own under its name in every state', () => {
    expect(toolLabel(call('code_semantic_search', 'Searched code'), 'running', none)).toBe('Searched code');
    expect(toolLabel(call('code_semantic_search', 'Searched code'), 'error', none)).toBe('Searched code');
  });
});

describe('thinkExcerpt', () => {
  it('shows the beginning of finished reasoning, on one line, without backticks', () => {
    const text = 'Let me look at the `mean` helper first.\nThen the tests for the empty list, and the edge cases after that, which are many.';
    const e = thinkExcerpt(text, false);
    expect(e.startsWith('Let me look at the mean helper first.')).toBe(true);
    expect(e).not.toMatch(/[`\n]/);
  });

  it('shows the end of live reasoning, starting at a word', () => {
    const text = 'Earlier I weighed several other ideas that did not matter in the end, and most of them were dropped quickly, so the error is in the division, so I check the tests first';
    const e = thinkExcerpt(text, true);
    expect(e.endsWith('check the tests first')).toBe(true);
    expect(e.length).toBeLessThanOrEqual(120);
    expect(e.startsWith('ror') || e.startsWith('divi')).toBe(false);
    expect(e).not.toMatch(/[`\n]/);
  });
});
