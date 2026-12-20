// @vitest-environment jsdom
// What a message runs with is fixed when Send is pressed: the mode, the model and the thinking budget
// stay with the text through the model check and the queue, and a queued row says so.
import './popoverShim';
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ApiProvider } from '../api/context';
import type { Bootstrap } from '../bindings/Bootstrap';
import type { Settings } from '../bindings/Settings';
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
/** A save the engine answers with what was saved, as it does. */
const saving = (over: Partial<Bootstrap> = {}) => async (settings: Settings) => boot({ ...over, settings });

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
const settle = () => act(async () => new Promise((r) => setTimeout(r, 40)));

async function chooseMode(name: string) {
  fireEvent.click(screen.getByRole('button', { name: /^Permission:/ }));
  fireEvent.click(await screen.findByRole('menuitemradio', { name: new RegExp(`^${name}`) }));
  await settle();
}

describe('a message keeps its mode from the moment Send was pressed', () => {
  it('during the model check, a change of mode does not reach the message', async () => {
    let release!: (v: { answers: boolean; detail: string }) => void;
    const check = new Promise<{ answers: boolean; detail: string }>((r) => (release = r));
    const api = fakeApi({ bootstrap: async () => boot({ conversations: chats }), saveSettings: saving({ conversations: chats }), checkModel: vi.fn(() => check) });
    const el = await mount(api);
    await act(async () => store.openChat('c1'));
    type(el, 'tidy the folder');
    enter(el);
    await act(async () => store.openChat('c2'));
    await act(async () => store.saveSettings({ mode: 'full-access', model: 'claude', turn_budget: 99 }));
    await act(async () => release({ answers: true, detail: 'Answers.' }));
    await waitFor(() => expect(api.sendMessage).toHaveBeenCalledTimes(1));
    expect(api.sendMessage.mock.calls[0][0]).toMatchObject({ conversation: 'c1', goal: 'tidy the folder', mode: 'workspace-write', model: 'qwen38-27b', turn_budget: null });
  });

  it('a queued message goes with its mode when the run ends, and its row names a mode that differs from the pill', async () => {
    let push!: (e: never[]) => void;
    let seq = 0;
    const api = fakeApi({
      bootstrap: async () => boot({ running: ['c1'], conversations: chats }),
      saveSettings: saving({ running: ['c1'], conversations: chats }),
      openConversation: async (id: string) => ({ info: info({ id }), events: [], blocked_reason: null }),
      attachRun: vi.fn(async (_: string, on: never) => {
        push = on;
      }),
    });
    const el = await mount(api);
    await waitFor(() => expect(push).toBeTruthy());
    const send = async (...events: unknown[]) =>
      act(async () => {
        push(events.map((event) => ({ conversation: 'c1', session: 's1', turn: 1, seq: ++seq, at: 1, event })) as never[]);
        await new Promise((r) => setTimeout(r, 40));
      });
    await send({ type: 'turn_started', goal: 'g', model: 'qwen38-27b' });
    await chooseMode('Full access');
    type(el, 'remove the build folder');
    enter(el);
    await settle();
    const queue = screen.getByRole('list', { name: 'Queued messages' });
    // The pill and the message agree: nothing more to say.
    expect(within(queue).queryByText('Full access')).toBeNull();
    await chooseMode('Workspace write');
    const word = within(queue).getByText('Full access');
    expect(word.querySelector('[data-dot="warn"]')).not.toBeNull();
    await send({ type: 'ended', status: 'done', answer: '', elapsed_s: 1, tool_calls: 0, guard_refusals: 0, tokens: 0 }, { type: 'run_closed', saved: true });
    await waitFor(() => expect(api.sendMessage).toHaveBeenCalledTimes(1));
    expect(api.sendMessage.mock.calls[0][0]).toMatchObject({ conversation: 'c1', goal: 'remove the build folder', mode: 'full-access' });
  });
});

describe('the model and the budget', () => {
  it('a saved model the config no longer defines shows as the default, and goes out as the default', async () => {
    const saved = { config_dir: null, workspace: '/work', model: 'retired', turn_budget: 50, mode: null, theme: 'system' };
    const api = fakeApi({ bootstrap: async () => boot({ settings: saved }) });
    const el = await mount(api);
    expect(screen.getByRole('button', { name: /qwen38-27b/ })).toBeTruthy();
    expect(screen.queryByText(/retired/)).toBeNull();
    type(el, 'hello');
    enter(el);
    await waitFor(() => expect(api.sendMessage).toHaveBeenCalledTimes(1));
    expect(api.sendMessage.mock.calls[0][0]).toMatchObject({ model: 'qwen38-27b', turn_budget: 50 });
  });

  it('the saved budget stays in the settings but is not sent for a model that cannot take one', async () => {
    const saved = { config_dir: null, workspace: '/work', model: 'claude', turn_budget: 50, mode: null, theme: 'system' };
    const api = fakeApi({ bootstrap: async () => boot({ settings: saved }) });
    const el = await mount(api);
    type(el, 'hello');
    enter(el);
    await waitFor(() => expect(api.sendMessage).toHaveBeenCalledTimes(1));
    expect(api.sendMessage.mock.calls[0][0]).toMatchObject({ model: 'claude', turn_budget: null });
    expect(store.getState().bootstrap?.settings.turn_budget).toBe(50);
  });
});
