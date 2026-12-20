import { describe, expect, it } from 'vitest';
import { firstLine, textOf } from './text';

describe('firstLine', () => {
  it('is the first line, trimmed', () => {
    expect(firstLine('fix it\nthen test')).toBe('fix it');
    expect(firstLine('  spaced  ')).toBe('spaced');
  });
});

describe('textOf', () => {
  it('joins strings and numbers, and ignores elements', () => {
    expect(textOf(['a', 1, ['b']])).toBe('a1b');
    expect(textOf({} as never)).toBe('');
  });
});
