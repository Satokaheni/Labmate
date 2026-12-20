// @vitest-environment jsdom
// The parser never throws on maths, however the marks, line breaks, lists, quotes and code fall; a text
// that did throw once would replace the whole answer with raw text.
import { cleanup } from '@testing-library/react';
import remarkGfm from 'remark-gfm';
import remarkMath from 'remark-math';
import remarkParse from 'remark-parse';
import { unified } from 'unified';
import { afterEach, describe, expect, it } from 'vitest';
import { Answer } from './Answer';
import { Markdown } from './Markdown';
import { mathRules } from './remarkMaths';
import { flat, withApi } from './testing';

afterEach(cleanup);

const parser = unified().use(remarkParse).use(remarkGfm).use(remarkMath, { singleDollarTextMath: false }).use(mathRules).freeze();

/** Every text the review of round 3 lists: a formula over three or more lines inside a paragraph, and kin. */
const THREE_LINES: [string, string, string][] = [
  ['\\[ over three lines in a sentence', 'The loss is \\[\nL = a + b\n\\] where a is x.', '<p>The loss is ⟦L = a + b⟧ where a is x.</p>'],
  ['a full stop after the closing bracket', '\\[\nL = a\n  + b\n\\].', '<p>⟦L = a + b⟧.</p>'],
  ['a comma after the closing bracket', '\\[\nL = a\n  + b\n\\],\nwhere $a$ is x.', '<p>⟦L = a + b⟧, where ⟦a⟧ is x.</p>'],
  ['an equation number', '\\[\nL = a\n  + b\n\\] (1)', '<p>⟦L = a + b⟧ (1)</p>'],
  ['\\(…\\) over three lines', 'where \\(a =\nb +\nc\\) holds', '<p>where ⟦a = b + c⟧ holds</p>'],
  ['$…$ over three lines', 'where $a =\nb +\nc$ holds', '<p>where ⟦a = b + c⟧ holds</p>'],
  ['\\[ over three lines in a list item', '- The loss is \\[\n  L = a + b\n  \\] where a is x.', '<ul><li>The loss is ⟦L = a + b⟧ where a is x.</li></ul>'],
  ['\\( over three lines in a quote', '> where \\(a =\n> b +\n> c\\) holds', '<blockquote><p>where ⟦a = b + c⟧ holds</p></blockquote>'],
  ['$…$ over three lines in a quote', '> where $a =\n> b +\n> c$ holds', '<blockquote><p>where ⟦a = b + c⟧ holds</p></blockquote>'],
  ['\\[ over four lines in a quote, text after', '> So \\[\n> a =\n> b +\n> c\n> \\] done.', '<blockquote><p>So ⟦a = b + c⟧ done.</p></blockquote>'],
];

describe('a formula over several lines inside a sentence', () => {
  for (const [name, md, html] of THREE_LINES) {
    it(`${name}: parses, and is a formula`, () => {
      expect(() => parser.parse(md)).not.toThrow();
      expect(flat(withApi(<Markdown text={md} />).container)).toBe(html);
    });
    it(`${name}: streamed one character at a time, never an error, same in the end`, () => {
      const { container, rerender } = withApi(<Answer text={md.slice(0, 1)} streaming />);
      for (let i = 1; i <= md.length; i++) rerender(<Answer text={md.slice(0, i)} streaming />);
      expect(flat(container).replace(/<\/?div>/g, '')).toBe(html);
    });
  }
});

/** A small seeded generator, so a failing text can be found again. */
function seeded(seed: number): (n: number) => number {
  let s = seed >>> 0;
  return (n) => {
    s = (Math.imul(s, 1664525) + 1013904223) >>> 0;
    return Math.floor((s / 2 ** 32) * n);
  };
}

const PIECES = [
  '\\[', '\\]', '\\].', '\\] where', '> \\[', '- \\[', '  \\[', '> \\]', '  \\]', '\\[ w', 'w \\]', '  + w', '- w', '> w', 'w', 'w', '', '',
  '$$', '$$w$$', '  w', '    w', '1. w', '```', '~~~', '\\(w', 'w\\)', '$w$ and $w', '$w', 'w$', '| w | \\[w |', '|---|---|', '# \\[w', '[^1]: w',
  '---', '=', '\\[ w = a \\]', '   $$', '\\\\', '\\$', '`\\(w`', '  \\(', '> $w', '2', '-',
];

describe('a seeded random text', () => {
  it('never makes the parser throw (4,000 texts of marks, line breaks, list marks, quotes and code)', { timeout: 120000 }, () => {
    const rnd = seeded(20261219);
    const thrown: string[] = [];
    for (let i = 0; i < 4000; i++) {
      const lines: string[] = [];
      for (let j = 0, n = 2 + rnd(8); j < n; j++) lines.push(PIECES[rnd(PIECES.length)]);
      const md = lines.join('\n');
      try {
        parser.parse(md);
      } catch {
        thrown.push(md);
      }
    }
    expect(thrown.slice(0, 5)).toEqual([]);
  });

  it('never reaches the error boundary, drawn at once or streamed (150 texts)', { timeout: 240000 }, () => {
    const rnd = seeded(77);
    const failed: string[] = [];
    for (let i = 0; i < 150; i++) {
      const lines: string[] = [];
      for (let j = 0, n = 2 + rnd(7); j < n; j++) lines.push(PIECES[rnd(PIECES.length)]);
      const md = lines.join('\n');
      try {
        withApi(<Markdown text={md} />);
        cleanup();
        const { rerender } = withApi(<Answer text={md.slice(0, 1)} streaming />);
        for (let k = 1; k <= md.length; k++) rerender(<Answer text={md.slice(0, k)} streaming />);
        cleanup();
      } catch {
        failed.push(md);
        cleanup();
      }
    }
    expect(failed.slice(0, 5)).toEqual([]);
  });
});
