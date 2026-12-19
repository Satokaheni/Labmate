// @vitest-environment jsdom
import { act, cleanup, fireEvent, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { Markdown } from './Markdown';
import { withApi } from './testing';

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe('a code block with no language', () => {
  it('is labelled text, not left empty', () => {
    withApi(<Markdown text={'```\nplain output\n```'} />);
    expect(screen.getByText('text')).toBeTruthy();
  });
});

describe('a code block', () => {
  it('shows its language and copies the code exactly', async () => {
    const written: string[] = [];
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText: async (t: string) => void written.push(t) },
    });
    const code = 'def average(xs):\n    return sum(xs) / len(xs)';
    withApi(<Markdown text={'```python\n' + code + '\n```'} />);
    expect(screen.getByText('python')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Copy' }));
    await waitFor(() => expect(written).toEqual([code]));
  });

  it('says Copied for a moment after a copy', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: async () => {} } });
    withApi(<Markdown text={'```rust\nfn a() {}\n```'} />);
    fireEvent.click(screen.getByRole('button', { name: 'Copy' }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'Copied' })).toBeTruthy());
    act(() => {
      vi.advanceTimersByTime(1500);
    });
    await waitFor(() => expect(screen.getByRole('button', { name: 'Copy' })).toBeTruthy());
  });
});

describe('a copy that fails', () => {
  it('does not say Copied', async () => {
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: vi.fn(() => Promise.reject(new Error('denied'))) } });
    withApi(<Markdown text={'```python\nx = 1\n```'} />);
    fireEvent.click(screen.getByRole('button', { name: 'Copy' }));
    await act(async () => {});
    expect(screen.queryByText('Copied')).toBeNull();
    expect(screen.getByRole('button', { name: 'Copy' })).toBeTruthy();
  });
});
