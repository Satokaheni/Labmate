// @vitest-environment jsdom
// The answer while it streams: finished blocks as Markdown, the block still arriving drawn as far as
// it can be, and a long tail kept plain so each frame stays cheap.
import { act, cleanup, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { Answer } from './Answer';
import { withApi } from './testing';

afterEach(cleanup);

describe('an answer still streaming', () => {
  it('a code block still arriving shows its language and its code, not the fence', () => {
    render(<Answer text={'Here:\n\n```python\nx = 1\n'} streaming />);
    expect(screen.getByText('python')).toBeTruthy();
    expect(screen.getByText('x = 1')).toBeTruthy();
    expect(screen.queryByText(/```/)).toBeNull();
  });

  it('a code block still arriving under a list step is drawn inside the step, with no extra spaces', () => {
    const { container } = render(<Answer text={'1. Run it:\n\n   ```python\n   x = 1\n   y = 2'} streaming />);
    const code = container.querySelector('li pre code');
    expect(code?.textContent).toBe('x = 1\ny = 2');
    expect(container.textContent).not.toContain('```');
  });

  it('a short unfinished paragraph is drawn as Markdown', () => {
    const { container } = render(<Answer text={'Done **now**'} streaming />);
    expect(container.querySelector('strong')?.textContent).toBe('now');
  });

  it('a long unfinished tail is still Markdown, only redrawn less often', () => {
    const { container } = render(<Answer text={'word '.repeat(500) + '**x**'} streaming />);
    expect(container.querySelector('strong')?.textContent).toBe('x');
  });

  it('a long tail is redrawn at most every 100 ms, and the last text is drawn when the answer ends', () => {
    vi.useFakeTimers();
    try {
      const long = 'word '.repeat(500);
      const { container, rerender } = render(<Answer text={long} streaming />);
      rerender(<Answer text={long + 'late '} streaming />);
      expect(container.textContent).not.toContain('late');
      act(() => vi.advanceTimersByTime(100));
      expect(container.textContent).toContain('late');
      rerender(<Answer text={long + 'late later '} streaming />);
      expect(container.textContent).not.toContain('later');
      rerender(<Answer text={long + 'late later '} streaming={false} />);
      expect(container.textContent).toContain('later');
    } finally {
      vi.useRealTimers();
    }
  });

  it('a finished answer is drawn as Markdown in full', () => {
    const { container } = render(<Answer text={'Done **now**'} streaming={false} />);
    expect(container.querySelector('strong')?.textContent).toBe('now');
  });

  it('a bare address at the very end of the stream is plain text until something follows it', () => {
    withApi(<Answer text={'See https://example.co'} streaming />);
    expect(screen.queryByRole('button', { name: /example\.co/ })).toBeNull();
    expect(screen.getByText(/https:\/\/example\.co/)).toBeTruthy();
  });

  it('an address followed by more text is a link', () => {
    withApi(<Answer text={'See https://example.com here'} streaming />);
    expect(screen.getByRole('button', { name: /example\.com/ })).toBeTruthy();
  });

  it('a line of only - under text is held back, not drawn as a heading', () => {
    const { container } = render(<Answer text={'The steps are:\n-'} streaming />);
    expect(container.querySelector('h1, h2')).toBeNull();
    expect(container.textContent).toContain('The steps are:');
  });
});
