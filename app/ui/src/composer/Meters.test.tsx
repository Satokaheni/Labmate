// @vitest-environment jsdom
import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { Meters } from './Meters';

afterEach(cleanup);

describe('Meters', () => {
  it('shows speed and context fill for the last call', () => {
    render(<Meters lastCall={{ tokensPerSecond: 38.4, promptTokens: 14300 }} contextWindow={65000} />);
    expect(screen.getByText('38 tok/s')).toBeTruthy();
    expect(screen.getByText('context 22% of 65k')).toBeTruthy();
  });

  it('shows nothing without a last call', () => {
    const { container } = render(<Meters lastCall={undefined} contextWindow={65000} />);
    expect(container.innerHTML).toBe('');
  });

  it('leaves out the context when the window is unknown', () => {
    render(<Meters lastCall={{ tokensPerSecond: 12, promptTokens: 500 }} contextWindow={0} />);
    expect(screen.getByText('12 tok/s')).toBeTruthy();
    expect(screen.queryByText(/context/)).toBeNull();
  });

  it('turns amber from 70% full', () => {
    render(<Meters lastCall={{ tokensPerSecond: 1, promptTokens: 45500 }} contextWindow={65000} />);
    expect(screen.getByText(/context 70%/).getAttribute('data-warn')).toBe('true');
  });
});
