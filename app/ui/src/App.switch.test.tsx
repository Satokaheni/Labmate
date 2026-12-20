// @vitest-environment jsdom
// Opening another chat starts it at its own bottom. This goes through App, so it fails if the key that
// App gives the chat column is taken away.
import { act, cleanup, fireEvent, screen, waitFor, render } from '@testing-library/react';
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from './App';
import { createReplayApi } from './api/replay';
import type { Store } from './state/model';

let contentHeight = 1600;
beforeAll(() => {
  Object.defineProperty(HTMLElement.prototype, 'scrollHeight', { configurable: true, get: () => contentHeight });
  Object.defineProperty(HTMLElement.prototype, 'clientHeight', { configurable: true, get: () => 300 });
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
  class FakeResizeObserver {
    observe() {}
    unobserve() {}
    disconnect() {}
  }
  vi.stubGlobal('ResizeObserver', FakeResizeObserver);
  window.history.replaceState({}, '', '/?dump=1');
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe('switching chats', () => {
  it('the other chat opens at its bottom, not where the first was left', async () => {
    const api = createReplayApi({ spec: null, wait: async () => {} });
    const boot = await api.bootstrap();
    const [a, b] = boot.conversations.map((c) => c.id);
    render(<App api={api} />);
    await waitFor(() => expect((window as unknown as { labmateStore?: Store }).labmateStore).toBeDefined());
    const store = (window as unknown as { labmateStore: Store }).labmateStore;
    await waitFor(() => expect(store.getState().list.length).toBeGreaterThan(1));
    // Both chats are read first: a chat that is still loading is not drawn, which would remount the view
    // by itself and hide a missing key.
    act(() => store.openChat(b));
    await waitFor(() => expect(screen.getByRole('log').querySelectorAll('section').length).toBeGreaterThan(0));
    act(() => store.openChat(a));
    const log = await screen.findByRole('log');
    // Wait until the first chat has its turns, so the scroll below is a reader's, not the load's.
    await waitFor(() => expect(log.querySelectorAll('section').length).toBeGreaterThan(0));
    await act(async () => {});
    // The reader scrolls up in the first chat.
    log.scrollTop = 200;
    fireEvent.scroll(log);
    contentHeight = 2400;
    act(() => store.openChat(b));
    await waitFor(() => expect(screen.getByRole('log').querySelectorAll('section').length).toBeGreaterThan(0));
    await act(async () => {});
    expect(screen.getByRole('log').scrollTop).toBe(2400);
  });
});
