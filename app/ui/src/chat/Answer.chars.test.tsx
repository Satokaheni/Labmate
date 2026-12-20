// @vitest-environment jsdom
// The streaming answer fed one character at a time. At every step no formula is red, no fence shows
// its marks as text, and no open maths shows as text outside its block. Each step is a new render.
import { cleanup, render } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { fixture } from '../state/testing';
import { Answer } from './Answer';
import { LIST_TEXTS, ROWS } from './maths.fixtures';
import { flat, withApi } from './testing';

afterEach(cleanup);

/** Every prefix of `text`, as the stream would show it, from `from` on. */
function feedEachCharacter(text: string, check: (shown: string, container: HTMLElement) => string | null, from = 1, step = 1) {
  const { container, rerender } = render(<Answer text={text.slice(0, from)} streaming />);
  const failures: string[] = [];
  for (let i = from; i <= text.length; i += step) {
    rerender(<Answer text={text.slice(0, i)} streaming />);
    const problem = check(text.slice(0, i), container);
    if (problem) failures.push(`after ${i} characters: ${problem}`);
    if (failures.length > 3) break;
  }
  return failures;
}

/** Text of the paragraphs, list items and headings: what a reader reads as words. */
function words(container: HTMLElement): string {
  return [...container.querySelectorAll('p, li, h1, h2, h3, h4')].map((el) => el.textContent ?? '').join('\n');
}

const MIXED = [
  'Mean and spread of the sample.',
  '',
  '\\[ a = b +',
  'c',
  '\\]',
  '',
  '1. First:',
  '',
  '   $$a=b$$',
  '',
  '2. Second',
  '3. Third',
  '',
  'It costs $5 for one and $10 for two. Set $HOME and $PATH first.',
  '',
  'Variance:',
  '',
  '$$',
  '\\sigma^2 = \\frac{1}{n}\\sum x_i',
  '$$',
  '',
  '\\[TODO fix this\\]',
  '',
  '```python',
  'x = 1',
  '```',
  '',
  'Done.',
].join('\n');

describe('the stream, one character at a time', () => {
  // One character at a time is a render per character: give it time.
  it('never shows a red formula, a raw fence, or raw maths in the words', { timeout: 60000 }, () => {
    const failures = feedEachCharacter(MIXED, (shown, container) => {
      if (container.querySelector('.katex-error')) return 'a formula is red';
      if (words(container).includes('```')) return 'a fence shows its marks as text';
      if (/\$\$|\\\[|\\\]/.test(words(container)) && !shown.includes('\\[TODO')) return 'maths shows as text';
      return null;
    });
    expect(failures).toEqual([]);
  });

  it('a closed code block longer than 2,000 characters stays a code block', { timeout: 60000 }, () => {
    const code = Array.from({ length: 120 }, (_, i) => `value_${i} = compute(${i}, "text")`).join('\n');
    const text = `Intro.\n\n\`\`\`python\n${code}\n\`\`\`\n\nAfter.`;
    expect(text.length).toBeGreaterThan(2000);
    const failures = feedEachCharacter(
      text,
      (_shown, container) => {
        if (words(container).includes('```')) return 'the fence shows as text';
        return null;
      },
      1,
      37,
    );
    expect(failures).toEqual([]);
  });

  it('an open display formula shows its source, not a red error, until it closes', { timeout: 60000 }, () => {
    const text = 'Here:\n\n$$\n\\sigma^2 = \\frac{1}{n}\\sum (x_i - \\bar{x})^2\n$$\n';
    const failures = feedEachCharacter(text, (shown, container) => {
      if (container.querySelector('.katex-error')) return `red at ${shown.length}`;
      return null;
    });
    expect(failures).toEqual([]);
  });
});

describe('every maths text of the review tables, one character at a time', () => {
  /** The words and the shape of what is on screen, without the wrappers a streamed answer has per block. */
  const settled = (c: HTMLElement) => flat(c).replace(/<\/?div>/g, '');

  const streamAnswer = fixture('stream').find((e) => e.event.type === 'ended');
  const texts: [string, string][] = [
    ['the stream fixture', streamAnswer && streamAnswer.event.type === 'ended' ? streamAnswer.event.answer : ''],
    ['the mixed text', MIXED],
    ...ROWS.map(([name, md]): [string, string] => [name, md]),
    ...LIST_TEXTS,
    ['a list with a code block', '1. Run it:\n\n   ```python\n   x = 1\n   y = 2\n   ```\n\n2. Then check it.'],
    ['a list with formulas', '1. Set \\(n\\) first.\n2. Then\n   \\[\n   x = \\frac{1}{n}\n   \\]\n3. Done, with **$5** spent.'],
  ];

  it('has texts to feed', () => expect(texts.every(([, t]) => t.length > 0)).toBe(true));

  for (const [name, md] of texts) {
    it(`${name}: no red formula, no raw fence, nothing much shorter, the same in the end`, { timeout: 120000 }, () => {
      const { container, rerender } = withApi(<Answer text={md.slice(0, 1)} streaming />);
      let longest = 0;
      for (let i = 1; i <= md.length; i++) {
        rerender(<Answer text={md.slice(0, i)} streaming />);
        expect(container.querySelector('.katex-error'), `a red formula after ${i} characters`).toBeNull();
        expect(words(container), `a raw fence after ${i} characters`).not.toContain('```');
        const length = (container.textContent ?? '').length;
        // A formula shown as source turns into its drawing, which is longer; a line is about 80 characters.
        expect(length, `the text shrank after ${i} characters`).toBeGreaterThanOrEqual(longest - 80);
        longest = Math.max(longest, length);
      }
      const streamed = settled(container);
      cleanup();
      const once = withApi(<Answer text={md} streaming={false} />);
      expect(streamed).toBe(settled(once.container));
    });
  }
});
