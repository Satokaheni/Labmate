// @vitest-environment jsdom
// What `\[…\]` is (R66): maths when it holds a LaTeX command; without one, maths when it has an operator
// and fewer than two ordinary words; anything else stays text, with its brackets.
import { cleanup } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { Markdown } from './Markdown';
import { flat, withApi } from './testing';

afterEach(cleanup);

const shown = (md: string) => flat(withApi(<Markdown text={md} />).container);

const TEXT: [string, string][] = [
  ['\\[1\\]', '[1]'],
  ['\\[1, 2\\]', '[1, 2]'],
  ['\\[1-3\\]', '[1-3]'],
  ['\\[x\\]', '[x]'],
  ['\\[Smith, 2020\\]', '[Smith, 2020]'],
  ['\\[INFO\\]', '[INFO]'],
  ['\\[TODO: rename user_id\\]', '[TODO: rename user_id]'],
  ['\\[see file_name.py\\]', '[see file_name.py]'],
  ['\\[TODO fix this\\]', '[TODO fix this]'],
  ['\\[user_id\\]', '[user_id]'],
  ['\\[x86_64\\]', '[x86_64]'],
  ['\\[C++\\]', '[C++]'],
  ['\\[<name>\\]', '[<name>]'],
];

describe('brackets that are not maths keep their brackets', () => {
  for (const [md, text] of TEXT) it(md, () => expect(shown(md)).toBe(`<p>${text}</p>`));

  it('a bracketed word at the start of a line, with text after it', () => {
    expect(shown('\\[INFO\\] starting')).toBe('<p>[INFO] starting</p>');
  });

  it('a task box in a list', () => {
    expect(shown('- \\[x\\] done')).toBe('<ul><li>[x] done</li></ul>');
  });
});

describe('formulas with words in their subscripts are maths', () => {
  const FORMULAS = [
    '\\mathcal{L}_{total} = \\mathcal{L}_{recon} + \\beta \\mathcal{L}_{KL}',
    'L_{train} < L_{test}',
    '\\theta_{new} = \\theta_{old} - \\eta \\nabla L',
    'L_train < L_test',
    'N_{train} = 0.8 N_{total}',
    'a + b',
    'y > 0',
    'x^2',
    'accuracy = \\frac{correct}{total}',
    '\\text{loss} = \\text{mean}(x)',
    '\\begin{cases} 1 & \\text{if } x > 0 \\\\ 0 & \\text{otherwise} \\end{cases}',
  ];
  for (const f of FORMULAS) {
    it(f, () => {
      const html = shown(`\\[ ${f} \\]`);
      expect(html.startsWith('⟦D:'), html).toBe(true);
    });
    it(`${f}, inside a sentence`, () => {
      expect(shown(`So \\[ ${f} \\] holds.`)).toMatch(/^<p>So ⟦/);
    });
  }
});

describe('an unclosed \\[ in a finished answer', () => {
  it('leaves what follows it drawn as what it is', () => {
    const out = shown('\\[ not closed\n\n- one\n- two\n\n> quoted');
    expect(out).toContain('<ul>');
    expect(out).toContain('<blockquote>');
  });
  it('also when the list follows on the next line', () => {
    const out = shown('\\[ not closed\n- one\n- two');
    expect(out).toContain('<li>');
  });
});
