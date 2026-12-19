// @vitest-environment jsdom
// A turn that cannot be drawn is shown as its raw text, and the other turns are left alone.
import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { TurnBoundary } from './TurnBoundary';

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

function Broken(): React.ReactElement {
  throw new Error('a bad step');
}

describe('a turn that cannot be drawn', () => {
  it('shows its raw text in its place, with a line saying it could not be drawn', () => {
    vi.spyOn(console, 'error').mockImplementation(() => {});
    render(
      <TurnBoundary raw="The goal&#10;The answer">
        <Broken />
      </TurnBoundary>,
    );
    expect(screen.getByText("This message couldn't be drawn.")).toBeTruthy();
    expect(screen.getByText(/The goal/)).toBeTruthy();
  });

  it('draws the turn as it is when nothing fails', () => {
    render(
      <TurnBoundary raw="x">
        <span>fine</span>
      </TurnBoundary>,
    );
    expect(screen.getByText('fine')).toBeTruthy();
  });
});
