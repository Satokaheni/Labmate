// @vitest-environment jsdom
// The slower redraw of a long block still arriving. The timer applies to the block's own length; while
// it waits, the text last drawn stays on screen and never gets shorter.
import { act, cleanup, render } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { Answer } from './Answer';

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

const WORDS = 'some words of the answer, ';

/** One long paragraph of at least `n` characters. */
const paragraph = (n: number) => WORDS.repeat(Math.ceil(n / WORDS.length));

describe('crossing the length where the redraw slows down', () => {
  for (const edge of [2000, 8000]) {
    it(`the text on screen never gets shorter around ${edge.toLocaleString()} characters`, () => {
      vi.useFakeTimers();
      vi.setSystemTime(1e12);
      const text = paragraph(edge + 400);
      const { container, rerender } = render(<Answer text={text.slice(0, edge - 300)} streaming />);
      let before = (container.textContent ?? '').length;
      for (let i = edge - 299; i <= edge + 300; i += 25) {
        rerender(<Answer text={text.slice(0, i)} streaming />);
        const now = (container.textContent ?? '').length;
        expect(now, `at ${i} characters`).toBeGreaterThanOrEqual(before);
        before = now;
      }
      act(() => vi.advanceTimersByTime(600));
      expect((container.textContent ?? '').length).toBeGreaterThan(before - 1);
    });
  }
});

describe('the timer follows the block still arriving, not the whole answer', () => {
  it('a short last paragraph after 10,000 characters of finished ones is drawn on every frame', () => {
    vi.useFakeTimers();
    vi.setSystemTime(1e12);
    const done = `${paragraph(300)}\n\n`.repeat(40);
    expect(done.length).toBeGreaterThan(8000);
    const { container, rerender } = render(<Answer text={`${done}Last`} streaming />);
    let draws = 0;
    let previous = container.textContent;
    for (let i = 1; i <= 30; i++) {
      rerender(<Answer text={`${done}Last w${i}`} streaming />);
      act(() => vi.advanceTimersByTime(16));
      if (container.textContent !== previous) draws++;
      previous = container.textContent;
    }
    expect(draws).toBe(30);
  });

  it('a long block waits for its interval, by its own length', () => {
    vi.useFakeTimers();
    vi.setSystemTime(1e12);
    const long = paragraph(2500);
    const { container, rerender } = render(<Answer text={long} streaming />);
    rerender(<Answer text={`${long}late`} streaming />);
    expect(container.textContent).not.toContain('late');
    act(() => vi.advanceTimersByTime(100));
    expect(container.textContent).toContain('late');
  });

  it('when the block ends, the next one starts fresh: its first words show at once, the old block whole', () => {
    vi.useFakeTimers();
    vi.setSystemTime(1e12);
    const long = paragraph(3000);
    const { container, rerender } = render(<Answer text={long} streaming />);
    rerender(<Answer text={`${long}tail end\n\nNext`} streaming />);
    expect(container.textContent).toContain('tail end');
    expect(container.textContent).toContain('Next');
  });

  it('no timer is left when the answer is taken off the screen', () => {
    vi.useFakeTimers();
    const long = paragraph(2500);
    const { rerender, unmount } = render(<Answer text={long} streaming />);
    rerender(<Answer text={`${long}more`} streaming />);
    expect(vi.getTimerCount()).toBe(1);
    unmount();
    expect(vi.getTimerCount()).toBe(0);
  });
});
