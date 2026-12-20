// @vitest-environment jsdom
// Maths is decided while the Markdown is parsed. Each row is a text the model writes and the HTML it
// must come out as: a formula is shown as ⟦tex⟧ (⟦D:tex⟧ when it is display maths), links as <a>.
import { cleanup } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { Markdown } from './Markdown';
import { ROWS } from './maths.fixtures';
import { flat, withApi } from './testing';

afterEach(cleanup);

/** What a reader gets from `md`, with every formula replaced by its TeX source. */
function shown(md: string, streaming = false): string {
  const { container } = withApi(<Markdown text={md} unfinished={streaming} />);
  return flat(container);
}

describe('every row of the review tables, drawn at once', () => {
  for (const [name, md, html] of ROWS) {
    it(name, () => expect(shown(md)).toBe(html));
  }
});

describe('maths in lists', () => {
  it('a $$ line under a step keeps the list whole', () => {
    expect(shown('1. First:\n   $$a=b$$\n   then more\n2. Second\n3. Third')).toBe(
      '<ol><li>First: ⟦D:a=b⟧ then more</li><li>Second</li><li>Third</li></ol>',
    );
  });

  it('a \\[ block under a step keeps the list whole', () => {
    expect(shown('1. First:\n   \\[a=b\\]\n2. Second')).toBe('<ol><li>First: ⟦D:a=b⟧ </li><li>Second</li></ol>');
  });

  it('a \\[ block over lines under a step, with + and = lines', () => {
    expect(shown('1. First:\n   \\[\n   x\n   + y\n   =\n   z\n   \\]\n2. Second')).toBe(
      '<ol><li>First: ⟦D:x + y = z⟧ </li><li>Second</li></ol>',
    );
  });

  it('\\(n\\) in a list item', () => {
    expect(shown('- the size \\(n\\)\n- the mean \\(\\mu\\)')).toBe('<ul><li>the size ⟦n⟧</li><li>the mean ⟦\\mu⟧</li></ul>');
  });

  it('a multi-line $$ under a step', () => {
    expect(shown('1. First:\n\n   $$\n   a = b\n   $$\n\n2. Second')).toBe(
      '<ol><li> <p>First:</p> ⟦D:a = b⟧ </li><li> <p>Second</p> </li></ol>',
    );
  });
});

describe('code is never changed by maths', () => {
  it('a formula in an indented block stays code', () => {
    const c = withApi(<Markdown text={'Text:\n\n    $$x^2$$\n    \\[y^2\\]\n'} />).container;
    expect(c.querySelector('pre')?.textContent).toContain('$$x^2$$');
    expect(c.querySelector('pre')?.textContent).toContain('\\[y^2\\]');
    expect(c.querySelector('.katex')).toBeNull();
  });

  it('formulas in a four-backtick fence stay code', () => {
    const c = withApi(<Markdown text={'````md\n```\n$$x^2$$\n\\[y^2\\]\n\\(z\\) $a$\n```\n````'} />).container;
    expect(c.querySelector('pre')?.textContent).toBe('```\n$$x^2$$\n\\[y^2\\]\n\\(z\\) $a$\n```');
    expect(c.querySelector('.katex')).toBeNull();
  });
});
