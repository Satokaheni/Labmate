// @vitest-environment jsdom
// The answer while it streams: finished blocks as Markdown, the block still arriving drawn as far as
// it can be, and a long tail kept plain so each frame stays cheap.
import { cleanup, screen } from '@testing-library/react';
import { render } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { Answer } from './Answer';

afterEach(cleanup);

describe('an answer still streaming', () => {
  it('a code block still arriving shows its language and its code, not the fence', () => {
    render(<Answer text={'Here:\n\n```python\nx = 1\n'} streaming />);
    expect(screen.getByText('python')).toBeTruthy();
    expect(screen.getByText('x = 1')).toBeTruthy();
    expect(screen.queryByText(/```/)).toBeNull();
  });

  it('a short unfinished paragraph is drawn as Markdown', () => {
    const { container } = render(<Answer text={'Done **now**'} streaming />);
    expect(container.querySelector('strong')?.textContent).toBe('now');
  });

  it('a long unfinished tail stays plain text', () => {
    const { container } = render(<Answer text={'word '.repeat(500) + '**x**'} streaming />);
    expect(container.querySelector('strong')).toBeNull();
  });

  it('a finished answer is drawn as Markdown in full', () => {
    const { container } = render(<Answer text={'Done **now**'} streaming={false} />);
    expect(container.querySelector('strong')?.textContent).toBe('now');
  });
});
