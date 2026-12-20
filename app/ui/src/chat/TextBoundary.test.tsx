// @vitest-environment jsdom
// A text that cannot be drawn is shown as its raw words, in its place; whatever is around it is left alone.
import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { TextBoundary } from './TextBoundary';

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

function Broken(): React.ReactElement {
  throw new Error('a bad text');
}

describe('a text that cannot be drawn', () => {
  it('shows its raw words in its place, with a line saying it could not be drawn', () => {
    vi.spyOn(console, 'error').mockImplementation(() => {});
    render(
      <TextBoundary raw="The raw answer" ended={false}>
        <Broken />
      </TextBoundary>,
    );
    expect(screen.getByText("This text couldn't be drawn.")).toBeTruthy();
    expect(screen.getByText('The raw answer')).toBeTruthy();
  });

  it('draws the text as it is when nothing fails', () => {
    render(
      <TextBoundary raw="x" ended={false}>
        <span>fine</span>
      </TextBoundary>,
    );
    expect(screen.getByText('fine')).toBeTruthy();
  });
});

describe('a text that failed once', () => {
  function Flaky({ text, fail }: { text: string; fail: boolean }): React.ReactElement {
    if (fail) throw new Error('one bad frame');
    return <p>{text}</p>;
  }

  it('is drawn again when its text changes', () => {
    vi.spyOn(console, 'error').mockImplementation(() => {});
    const { rerender } = render(
      <TextBoundary raw="first" ended={false}>
        <Flaky text="first" fail />
      </TextBoundary>,
    );
    expect(screen.getByText("This text couldn't be drawn.")).toBeTruthy();
    rerender(
      <TextBoundary raw="first, and more" ended={false}>
        <Flaky text="first, and more" fail={false} />
      </TextBoundary>,
    );
    expect(screen.getByText('first, and more')).toBeTruthy();
    expect(screen.queryByText("This text couldn't be drawn.")).toBeNull();
  });

  it('is drawn again when the turn ends, though its text did not change', () => {
    vi.spyOn(console, 'error').mockImplementation(() => {});
    const { rerender } = render(
      <TextBoundary raw="same" ended={false}>
        <Flaky text="same" fail />
      </TextBoundary>,
    );
    expect(screen.getByText("This text couldn't be drawn.")).toBeTruthy();
    rerender(
      <TextBoundary raw="same" ended>
        <Flaky text="same" fail={false} />
      </TextBoundary>,
    );
    expect(screen.getByText('same')).toBeTruthy();
    expect(screen.queryByText("This text couldn't be drawn.")).toBeNull();
  });
});
