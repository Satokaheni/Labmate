// @vitest-environment jsdom
// A finished block of a streaming answer is not parsed again while the next one arrives.
import { render } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { Answer } from './Answer';

const seen = vi.hoisted(() => new Map<string, number>());
vi.mock('react-markdown', () => ({
  default: ({ children }: { children: string }) => {
    seen.set(children, (seen.get(children) ?? 0) + 1);
    return <div>{children}</div>;
  },
}));

describe('a streaming answer', () => {
  it('finished blocks are parsed once, however much more arrives', () => {
    seen.clear();
    const view = render(<Answer text={'One.\n\nTwo.\n\nThree'} streaming />);
    expect(seen.get('One.\n\n')).toBe(1);
    expect(seen.get('Two.\n\n')).toBe(1);
    for (let i = 0; i < 5; i++) {
      view.rerender(<Answer text={`One.\n\nTwo.\n\nThree${' more'.repeat(i + 1)}`} streaming />);
    }
    expect(seen.get('One.\n\n')).toBe(1);
    expect(seen.get('Two.\n\n')).toBe(1);
  });
});
