import { describe, expect, it } from 'vitest';
import { visibleText } from './visibleText';

describe('visibleText', () => {
  it('draws a right-to-left override as a mark, and says it changed', () => {
    expect(visibleText('echo \u202Egpj')).toEqual({ text: 'echo ⟨U+202E⟩gpj', changed: true });
  });

  it('draws zero-width and isolate characters as marks', () => {
    expect(visibleText('rm\u200B -rf \u2066build\u2069').text).toBe('rm⟨U+200B⟩ -rf ⟨U+2066⟩build⟨U+2069⟩');
  });

  it('leaves plain spaces, tabs and line breaks as they are', () => {
    expect(visibleText('a\tb  c\nd')).toEqual({ text: 'a\tb  c\nd', changed: false });
  });

  it('does not change ordinary text, accents or non-Latin letters', () => {
    expect(visibleText('café にほ')).toEqual({ text: 'café にほ', changed: false });
  });
});
