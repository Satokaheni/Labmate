// @vitest-environment jsdom
// Maths in an answer: which text is drawn as a formula, and which stays as the model wrote it.
import { cleanup } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { Markdown } from './Markdown';
import { withApi } from './testing';

afterEach(cleanup);

function drawn(text: string) {
  return withApi(<Markdown text={text} />).container;
}

describe('a formula in the paragraph it belongs to', () => {
  it('a paragraph that holds only one $$…$$ is display maths', () => {
    expect(drawn('Before.\n\n$$a = b$$\n\nAfter.').querySelector('.katex-display')).not.toBeNull();
  });

  it('a $$…$$ under a numbered step is display maths, and the list stays whole', () => {
    const c = drawn('1. First:\n\n   $$a=b$$\n\n2. Second\n3. Third');
    expect(c.querySelectorAll('ol > li').length).toBe(3);
    expect(c.querySelector('li .katex-display')).not.toBeNull();
  });

  it('two $$…$$ on one line are two inline formulas, not an error', () => {
    const c = drawn('$$a$$ and $$b$$');
    expect(c.querySelectorAll('.katex').length).toBe(2);
    expect(c.querySelector('.katex-error')).toBeNull();
  });

  it('\\[…\\] over three lines is one display formula, and the text after it stays text', () => {
    const c = drawn('\\[ a = b +\nc\n\\]\n\nAfter the formula.');
    expect(c.querySelector('.katex-display')).not.toBeNull();
    expect(c.textContent).toContain('After the formula.');
  });

  it('\\(…\\) inside a sentence is an inline formula', () => {
    expect(drawn('Let \\(x^2\\) be small.').querySelector('.katex')).not.toBeNull();
  });

  it('\\[TODO …\\] has no maths in it and stays text', () => {
    const c = drawn('\\[TODO fix this\\]');
    expect(c.querySelector('.katex')).toBeNull();
    expect(c.textContent).toContain('TODO fix this');
  });
});

describe('code is never changed by maths', () => {
  it('a formula in an indented block stays code', () => {
    const c = drawn('Text:\n\n    $$x^2$$\n');
    expect(c.querySelector('pre')?.textContent).toContain('$$x^2$$');
    expect(c.querySelector('.katex')).toBeNull();
  });

  it('a formula in a four-backtick fence stays code', () => {
    const c = drawn('````\n$$x^2$$\n````');
    expect(c.querySelector('pre')?.textContent).toContain('$$x^2$$');
    expect(c.querySelector('.katex')).toBeNull();
  });
});

describe('a single dollar sign (Pandoc rule)', () => {
  it('a price is text, not maths', () => {
    expect(drawn('It costs $5 for one and $10 for two.').querySelector('.katex')).toBeNull();
    expect(drawn('It costs $5 for one and $10 for two.').textContent).toBe('It costs $5 for one and $10 for two.');
  });

  it('shell variables are text', () => {
    const c = drawn('Set $HOME and $PATH first.');
    expect(c.querySelector('.katex')).toBeNull();
    expect(c.textContent).toBe('Set $HOME and $PATH first.');
  });

  it('$x$ is maths', () => expect(drawn('$x$').querySelector('.katex')).not.toBeNull());
  it('$n = 0$. is maths', () => expect(drawn('$n = 0$.').querySelector('.katex')).not.toBeNull());
  it('between $a$ and $b$ is two formulas', () => {
    expect(drawn('between $a$ and $b$').querySelectorAll('.katex').length).toBe(2);
  });
});
