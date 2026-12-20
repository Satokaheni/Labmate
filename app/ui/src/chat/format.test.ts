import { describe, expect, it } from 'vitest';
import { formatSeconds, formatTokens, guardWords, thinkExcerpt, toolCount } from './format';
import { safeHref } from './links';

describe('formatSeconds', () => {
  it('reads an hour or more as hours and minutes', () => {
    expect(formatSeconds(3900)).toBe('1h 5m');
    expect(formatSeconds(3600)).toBe('1h 0m');
    expect(formatSeconds(3599)).toBe('59m 59s');
  });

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

describe('guard refusals', () => {
  it('says a read-only refusal as a permission, not an edit', () => {
    expect(guardWords('permission', 'deny')).toBe('Not allowed in read-only mode');
  });

  it('keeps the edit wording for other guards that refuse an edit', () => {
    expect(guardWords('scope', 'deny')).toBe('Edit refused by the scope guard');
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

describe('thinkExcerpt on very long reasoning', () => {
  it('gives the same line as before from the start or the end of a huge text', () => {
    const big = `${'start words '.repeat(5)}${'filler '.repeat(50000)}the last words`;
    expect(thinkExcerpt(big, false).startsWith('start words start words')).toBe(true);
    expect(thinkExcerpt(big, false).length).toBeLessThanOrEqual(120);
    expect(thinkExcerpt(big, true).endsWith('the last words')).toBe(true);
    expect(thinkExcerpt(big, true).length).toBeLessThanOrEqual(120);
  });
});
