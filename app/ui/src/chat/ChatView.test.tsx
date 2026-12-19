// @vitest-environment jsdom
import { act, cleanup, fireEvent, screen } from '@testing-library/react';
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { fixture } from '../state/testing';
import { ChatView } from './ChatView';
import { chatOf, envelopes, turnStarted, withApi } from './testing';

// jsdom does no layout. Give every element a fixed viewport and a content height the test sets,
// and keep the scroll position the view writes, so following the bottom can be checked.
let contentHeight = 1000;
let viewport = 300;
// Every scrollTop the view writes, so a test can tell whether the view pinned.
let writes: number[] = [];

beforeAll(() => {
  Object.defineProperty(HTMLElement.prototype, 'scrollHeight', { configurable: true, get: () => contentHeight });
  Object.defineProperty(HTMLElement.prototype, 'clientHeight', { configurable: true, get: () => viewport });
  Object.defineProperty(HTMLElement.prototype, 'scrollTop', {
    configurable: true,
    get(this: HTMLElement & { _top?: number }) {
      return this._top ?? 0;
    },
    set(this: HTMLElement & { _top?: number }, v: number) {
      writes.push(v);
      this._top = v;
    },
  });
});

beforeEach(() => {
  contentHeight = 1000;
  viewport = 300;
  writes = [];
});

afterEach(cleanup);

function scroller(): HTMLElement {
  return screen.getByRole('log');
}

/** The reader scrolls to `top`, as a wheel or a scrollbar would, and the view hears it. */
function readerScrollsTo(top: number) {
  const el = scroller();
  el.scrollTop = top;
  fireEvent.scroll(el);
}

/** jsdom has no ResizeObserver: the test calls the callbacks itself, as a layout change would. */
let resized: Array<() => void> = [];
beforeEach(() => {
  resized = [];
  class FakeResizeObserver {
    constructor(cb: () => void) {
      resized.push(cb);
    }
    observe() {}
    unobserve() {}
    disconnect() {}
  }
  vi.stubGlobal('ResizeObserver', FakeResizeObserver);
});
afterEach(() => vi.unstubAllGlobals());

describe('the chat column', () => {
  it('a layout change while following re-pins to the new bottom, with no render', () => {
    withApi(<ChatView chat={chatOf(fixture('stream'))} />);
    expect(scroller().scrollTop).toBe(1000);
    // The browser lays out a finished turn lazily: the content gets taller with no React render.
    contentHeight = 1600;
    act(() => resized.forEach((cb) => cb()));
    expect(scroller().scrollTop).toBe(1600);
  });

  it('a layout change does not pull back a reader who scrolled up', () => {
    withApi(<ChatView chat={chatOf(fixture('stream'))} />);
    readerScrollsTo(200);
    contentHeight = 1600;
    act(() => resized.forEach((cb) => cb()));
    expect(scroller().scrollTop).toBe(200);
  });

  it('opening a long chat lands at the bottom', () => {
    withApi(<ChatView chat={chatOf(fixture('stream'))} />);
    expect(scroller().scrollTop).toBe(contentHeight);
  });

  it('follows new content while the reader is at the bottom', () => {
    const { rerender } = withApi(<ChatView chat={chatOf(envelopes([turnStarted()]))} />);
    contentHeight = 1400;
    rerender(<ChatView chat={chatOf(envelopes([turnStarted(), { type: 'answer_delta', text: 'More text.' }]))} />);
    expect(scroller().scrollTop).toBe(1400);
  });

  it('leaves the reader where they scrolled up to, when new content comes in', () => {
    const { rerender } = withApi(<ChatView chat={chatOf(envelopes([turnStarted()]))} />);
    readerScrollsTo(200);
    contentHeight = 1400;
    rerender(<ChatView chat={chatOf(envelopes([turnStarted(), { type: 'answer_delta', text: 'More text.' }]))} />);
    expect(scroller().scrollTop).toBe(200);
  });

  it('unfolding a row does not jump the view', () => {
    withApi(<ChatView chat={chatOf(fixture('stream'))} />);
    readerScrollsTo(200);
    const think = screen.getByRole('button', { name: /Think/ });
    fireEvent.click(think);
    expect(scroller().scrollTop).toBe(200);
    expect(think.getAttribute('aria-expanded')).toBe('true');
  });

  it('a pending message shows its bubble alone', () => {
    withApi(<ChatView chat={chatOf([], { pending: 'Check the sums.' })} />);
    expect(screen.getByText('Check the sums.')).toBeTruthy();
    expect(screen.queryByRole('button', { name: /Think/ })).toBeNull();
  });


  it('unfolding a row at the bottom keeps the view still, and stops following', () => {
    withApi(<ChatView chat={chatOf(fixture('stream'))} />);
    fireEvent.click(screen.getByRole('button', { name: /Think/ }));
    // The open row makes the column taller: the view must not pin to the new bottom.
    contentHeight = 1800;
    act(() => resized.forEach((cb) => cb()));
    expect(scroller().scrollTop).toBe(1000);
    // New content later does not pull the reader along either.
    contentHeight = 2000;
    act(() => resized.forEach((cb) => cb()));
    expect(scroller().scrollTop).toBe(1000);
  });

  it('a shorter window re-pins to the bottom while following, so the bottom stays in view', () => {
    withApi(<ChatView chat={chatOf(fixture('stream'))} />);
    const before = writes.length;
    viewport = 200;
    act(() => resized.forEach((cb) => cb()));
    expect(writes.length).toBeGreaterThan(before);
    expect(scroller().scrollTop).toBe(1000);
  });

  it('a wheel up with nothing above to scroll does not stop following', () => {
    contentHeight = 200;
    const { rerender } = withApi(<ChatView chat={chatOf(envelopes([turnStarted()]))} />);
    // Shorter than the window, so the browser holds it at the top: there is nothing above to scroll to.
    scroller().scrollTop = 0;
    fireEvent.wheel(scroller(), { deltaY: -10 });
    contentHeight = 1400;
    rerender(<ChatView chat={chatOf(envelopes([turnStarted(), { type: 'answer_delta', text: 'More text.' }]))} />);
    expect(scroller().scrollTop).toBe(1400);
  });

  it('a row opened and closed at the bottom: following starts again, and new text follows', () => {
    const { rerender } = withApi(<ChatView chat={chatOf(fixture('stream'))} />);
    const think = screen.getByRole('button', { name: /Think/ });
    fireEvent.click(think);
    contentHeight = 1800;
    act(() => resized.forEach((cb) => cb()));
    fireEvent.click(think);
    contentHeight = 1000;
    act(() => resized.forEach((cb) => cb()));
    contentHeight = 1400;
    rerender(<ChatView chat={chatOf(fixture('stream'), { running: true })} />);
    act(() => resized.forEach((cb) => cb()));
    expect(scroller().scrollTop).toBe(1400);
  });

  it('a chat that still fits with a row open follows the text that arrives after it', () => {
    contentHeight = 200;
    const { rerender } = withApi(<ChatView chat={chatOf(fixture('stream'))} />);
    fireEvent.click(screen.getByRole('button', { name: /Think/ }));
    contentHeight = 250;
    act(() => resized.forEach((cb) => cb()));
    expect(scroller().scrollTop).toBe(250);
    contentHeight = 400;
    rerender(<ChatView chat={chatOf(fixture('stream'), { running: true })} />);
    expect(scroller().scrollTop).toBe(400);
  });

  it('an up key with nothing above to scroll does not stop following', () => {
    contentHeight = 200;
    const { rerender } = withApi(<ChatView chat={chatOf(envelopes([turnStarted()]))} />);
    scroller().scrollTop = 0;
    fireEvent.keyDown(scroller(), { key: 'ArrowUp' });
    contentHeight = 1400;
    rerender(<ChatView chat={chatOf(envelopes([turnStarted(), { type: 'answer_delta', text: 'More text.' }]))} />);
    expect(scroller().scrollTop).toBe(1400);
  });

  it('switching to another chat opens it at its bottom, not where the last chat was left', () => {
    const { rerender } = withApi(<ChatView key="a" chat={chatOf(fixture('stream'))} />);
    readerScrollsTo(200);
    contentHeight = 1600;
    rerender(<ChatView key="b" chat={chatOf(fixture('stream'))} />);
    expect(scroller().scrollTop).toBe(1600);
  });

  it('a message sent after an interrupted turn does not make that old turn look running', () => {
    withApi(<ChatView chat={chatOf(envelopes([turnStarted('Old goal')]), { running: true, pending: 'New message' })} />);
    expect(screen.queryByText(/Working/)).toBeNull();
    expect(screen.getByText('No end recorded')).toBeTruthy();
    expect(screen.getByText('New message')).toBeTruthy();
  });
});
