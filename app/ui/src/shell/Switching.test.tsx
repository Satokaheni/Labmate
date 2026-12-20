// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, type Mock } from 'vitest';
import { App } from '../App';
import type { OnEvents } from '../api/types';
import type { UiEnvelope } from '../bindings/UiEnvelope';
import type { Store } from '../state/model';
import { fakeApi, info } from './testing';

afterEach(cleanup);
beforeEach(() => {
  localStorage.clear();
  document.documentElement.dataset.platform = 'other';
  window.history.replaceState({}, '', '/?dump=1');
});

const storeOf = () => (window as unknown as { labmateStore: Store }).labmateStore;

/** The event callback the store gave the engine for one chat's attach. */
function attachFor(api: ReturnType<typeof fakeApi>, id: string): OnEvents {
  const call = (api.attachRun as Mock).mock.calls.find((c) => c[0] === id);
  if (!call) throw new Error(`no attach for ${id}`);
  return call[1] as OnEvents;
}

describe('switching chats', () => {
  it('a chat\'s typed draft is kept when another chat is open, and comes back', async () => {
    const api = fakeApi({ list: [info('a', { title: 'Chat A' }), info('b', { title: 'Chat B' })] });
    render(<App api={api} />);
    fireEvent.click(await screen.findByText('Chat A'));
    await waitFor(() => expect(storeOf().getState().open).toEqual({ kind: 'chat', id: 'a' }));
    act(() => storeOf().setDraft('half typed'));
    fireEvent.click(screen.getByText('Chat B'));
    await waitFor(() => expect(storeOf().getState().open).toEqual({ kind: 'chat', id: 'b' }));
    expect(storeOf().getState().chats.a.draft).toBe('half typed');
    fireEvent.click(screen.getByText('Chat A'));
    await waitFor(() => expect(storeOf().getState().chats.a.draft).toBe('half typed'));
  });

  it('events for chat A never change chat B, even while B is on screen', async () => {
    const api = fakeApi({ list: [info('a', { title: 'Chat A' }), info('b', { title: 'Chat B' })], running: ['a'] });
    render(<App api={api} />);
    await waitFor(() => expect(api.attachRun).toHaveBeenCalledWith('a', expect.any(Function)));
    fireEvent.click(await screen.findByText('Chat B'));
    await waitFor(() => expect(storeOf().getState().open).toEqual({ kind: 'chat', id: 'b' }));
    const event = (type: string, extra: Record<string, unknown> = {}): UiEnvelope =>
      ({ conversation: 'a', session: 's1', turn: 1, seq: null, at: 1000, event: { type, ...extra } }) as unknown as UiEnvelope;
    act(() => attachFor(api, 'a')([event('turn_started', { goal: 'Only for A', workspace: '/w', model: 'm1', permission_mode: 'read-only' })]));
    await waitFor(() => expect(storeOf().getState().chats.a.turns).toHaveLength(1));
    expect(storeOf().getState().chats.b?.turns ?? []).toHaveLength(0);
    expect(screen.queryByText('Only for A')).toBeNull();
  });

  it('a reload attaches to every running conversation', async () => {
    const api = fakeApi({ list: [info('a'), info('b')], running: ['a', 'b'] });
    render(<App api={api} />);
    await waitFor(() => expect(api.attachRun).toHaveBeenCalledTimes(2));
    expect(api.attachRun).toHaveBeenCalledWith('a', expect.any(Function));
    expect(api.attachRun).toHaveBeenCalledWith('b', expect.any(Function));
  });
});
