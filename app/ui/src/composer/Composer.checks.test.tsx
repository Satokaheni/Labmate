// @vitest-environment jsdom
// The model check and its failure belong to the chat the message was sent from.
import './popoverShim';
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ApiProvider } from '../api/context';
import { StoreProvider, useStore } from '../state/context';
import type { Store } from '../state/store';
import { Composer } from './Composer';
import { boot, fakeApi, info, type MockedApi } from './fakeApi';

afterEach(cleanup);

let store: Store = undefined as unknown as Store;
function Grab() {
  store = useStore();
  return null;
}
const chats = [info({ id: 'c1' }), info({ id: 'c2', title: 'Other', workspace: '/other' })];

async function mount(api: MockedApi) {
  render(
    <ApiProvider api={api}>
      <StoreProvider>
        <Grab />
        <Composer />
      </StoreProvider>
    </ApiProvider>,
  );
  await act(async () => {});
  return (await screen.findByRole('textbox', { name: 'Message Labmate' })) as HTMLTextAreaElement;
}
const type = (el: HTMLTextAreaElement, t: string) => {
  el.value = t;
  el.setSelectionRange(t.length, t.length);
  fireEvent.input(el);
};
const enter = (el: HTMLElement) => fireEvent.keyDown(el, { key: 'Enter' });

describe('a model check that is still going in one chat', () => {
  function twoChecks() {
    let first!: (v: { answers: boolean; detail: string }) => void;
    const held = new Promise<{ answers: boolean; detail: string }>((r) => (first = r));
    let n = 0;
    const checkModel = vi.fn(() => (++n === 1 ? held : Promise.resolve({ answers: true, detail: 'Answers.' })));
    return { checkModel, finishFirst: first };
  }

  it('does not hold up Enter in another chat', async () => {
    const { checkModel } = twoChecks();
    const api = fakeApi({ bootstrap: async () => boot({ conversations: chats }), checkModel });
    const el = await mount(api);
    await act(async () => store.openChat('c1'));
    type(el, 'for one');
    enter(el);
    await act(async () => store.openChat('c2'));
    type(el, 'for two');
    enter(el);
    await waitFor(() => expect(api.sendMessage).toHaveBeenCalledTimes(1));
    expect(api.sendMessage.mock.calls[0][0]).toMatchObject({ conversation: 'c2', goal: 'for two' });
  });

  it('when the model does not answer, says so on the chat it was sent from, with Retry, and marks its row as unseen', async () => {
    const { checkModel, finishFirst } = twoChecks();
    const api = fakeApi({ bootstrap: async () => boot({ conversations: chats }), checkModel });
    const el = await mount(api);
    await act(async () => store.openChat('c1'));
    type(el, 'for one');
    enter(el);
    await act(async () => store.openChat('c2'));
    type(el, 'for two');
    enter(el);
    await waitFor(() => expect(api.sendMessage).toHaveBeenCalledTimes(1));
    // The first check fails now, while c2 is on screen and has just sent: nothing of it shows in c2.
    await act(async () => finishFirst({ answers: false, detail: 'Not answering.' }));
    expect(screen.queryByRole('alert')).toBeNull();
    expect(store.getState().chats.c1).toMatchObject({ error: 'Not answering.', retry: true, errorUnseen: true });
    await act(async () => store.openChat('c1'));
    expect(screen.getByRole('alert').textContent).toContain('Not answering.');
    expect(screen.getByRole('button', { name: 'Retry' })).toBeTruthy();
    expect(el.value).toBe('for one');
    expect(store.getState().chats.c1.errorUnseen).toBe(false);
  });
});
