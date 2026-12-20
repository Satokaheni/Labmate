import { describe, expect, it } from 'vitest';
import { visibleText } from './visibleText';

const mark = (cp: string) => `⟨U+${cp}⟩`;

describe('visibleText', () => {
  it('draws a right-to-left override as a mark, and says it changed', () => {
    expect(visibleText('echo \u202Egpj')).toEqual({ text: `echo ${mark('202E')}gpj`, changed: true });
  });

  it('draws zero-width and isolate characters as marks', () => {
    expect(visibleText('rm\u200B -rf \u2066build\u2069').text).toBe(`rm${mark('200B')} -rf ${mark('2066')}build${mark('2069')}`);
  });

  it('leaves plain spaces, tabs and line feeds as they are', () => {
    expect(visibleText('a\tb  c\nd')).toEqual({ text: 'a\tb  c\nd', changed: false });
  });

  it('does not change ordinary text, accents or non-Latin letters', () => {
    expect(visibleText('café にほ')).toEqual({ text: 'café にほ', changed: false });
  });

  it('draws each control character, and a carriage return', () => {
    expect(visibleText('a\rb\u0007c').text).toBe(`a${mark('000D')}b${mark('0007')}c`);
  });

  it('draws tag characters, which can carry a hidden sentence', () => {
    const tags = String.fromCodePoint(0xe0068, 0xe0069); // tag h, tag i
    expect(visibleText(`x${tags}y`).text).toBe(`x${mark('E0068')}${mark('E0069')}y`);
  });

  it('draws the Hangul filler, line and paragraph separators, and other odd spaces', () => {
    expect(visibleText('x\u3164y').text).toBe(`x${mark('3164')}y`);
    expect(visibleText('x\u2028y\u2029z').text).toBe(`x${mark('2028')}y${mark('2029')}z`);
    expect(visibleText('a\u00A0b\u202Fc\u3000d').text).toBe(`a${mark('00A0')}b${mark('202F')}c${mark('3000')}d`);
  });

  it('draws variation selectors and joiners, also inside an ordinary emoji', () => {
    expect(visibleText('\u2764\uFE0F').changed).toBe(true);
    expect(visibleText('\u{1F469}\u200D\u{1F4BB}').text).toContain(mark('200D'));
  });

  it('draws the combining grapheme joiner and the Braille blank', () => {
    expect(visibleText('a\u034Fb').text).toBe(`a${mark('034F')}b`);
    expect(visibleText('a\u2800b').text).toBe(`a${mark('2800')}b`);
  });

  it('marks the review example: a tag-character sentence and odd separators', () => {
    const hidden = String.fromCodePoint(...[...'rm'].map((c) => 0xe0000 + c.codePointAt(0)!));
    const cmd = `git commit -m "fix${hidden}" x\u3164y\u2028z`;
    const { text, changed } = visibleText(cmd);
    expect(changed).toBe(true);
    expect(text).toContain(mark('3164'));
    expect(text).toContain(mark('2028'));
    expect(text).toContain(mark('E0072'));
    expect(text).not.toMatch(/[\u{E0000}-\u{E007F}\u2028\u3164]/u);
  });
});
