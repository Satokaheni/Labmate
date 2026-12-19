// @vitest-environment jsdom
import { act, cleanup, fireEvent, screen } from '@testing-library/react';
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { fixture } from '../state/testing';
import { ChatView } from './ChatView';
import { chatOf, envelopes, turnStarted, withApi } from './testing';

// jsdom does no layout. Give every element a fixed viewport and a content height the test sets,
// and keep the scroll position the view writes, so following the bottom can be checked.
let contentHeight = 1000;
const VIEWPORT = 300;

beforeAll(() => {
  Object.defineProperty(HTMLElement.prototype, 'scrollHeight', { configurable: true, get: () => contentHeight });
  Object.defineProperty(HTMLElement.prototype, 'clientHeight', { configurable: true, get: () => VIEWPORT });
  Object.defineProperty(HTMLElement.prototype, 'scrollTop', {
    configurable: true,
    get(this: HTMLElement & { _top?: number }) {
      return this._top ?? 0;
    },
    set(this: HTMLElement & { _top?: number }, v: number) {
      this._top = v;
    },
  });
});

beforeEach(() => {
  contentHeight = 1000;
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

  it('a finished turn is marked so the view can skip drawing it off screen', () => {
    const { container } = withApi(<ChatView chat={chatOf(fixture('clean'))} />);
    expect(container.querySelector('[data-finished="true"]')).not.toBeNull();
  });

  it('a turn still running is not marked finished', () => {
    const { container } = withApi(<ChatView chat={chatOf(envelopes([turnStarted(), { type: 'model_call', summary: false }]), { running: true })} />);
    expect(container.querySelector('[data-finished="true"]')).toBeNull();
  });
});

// Silences the unused warning for act, which tests with timers use.
void act;
