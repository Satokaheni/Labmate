// @vitest-environment jsdom
import './popoverShim';
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ApiProvider } from '../api/context';
import { StoreProvider, useStore } from '../state/context';
import type { Store } from '../state/store';
import { Composer } from './Composer';
import { boot, fakeApi, info, type MockedApi } from './fakeApi';

afterEach(() => { cleanup(); vi.useRealTimers(); });
let store: Store;
function Grab() { store = useStore(); return null; }
async function mount(api: MockedApi) {
  render(<ApiProvider api={api}><StoreProvider><Grab /><Composer /></StoreProvider></ApiProvider>);
  await act(async () => {});
  return (await screen.findByRole('textbox', { name: 'Message Labmate' })) as HTMLTextAreaElement;
}
const type = (el: HTMLTextAreaElement, t: string) => { el.value = t; el.setSelectionRange(t.length, t.length); fireEvent.input(el); };
const enter = (el: HTMLElement, over = {}) => fireEvent.keyDown(el, { key: 'Enter', ...over });
const deferred = <T,>() => { let resolve!: (v: T) => void; let reject!: (e: unknown) => void; const promise = new Promise<T>((a, b) => { resolve = a; reject = b; }); return { promise, resolve, reject }; };
const frame = () => act(async () => { await new Promise((r) => setTimeout(r, 40)); });

const chats = [info({ id: 'c1' }), info({ id: 'c2', title: 'Other', workspace: '/other' })];
function env(conversation: string, seq: number, event: unknown) {
  return { conversation, session: 's1', turn: 1, seq, at: 1, event } as never;
}
/** A running chat c1 whose live events the test pushes. */
async function live(over = {}) {
  let push!: (e: never[]) => void;
  const api = fakeApi({
    bootstrap: async () => boot({ running: ['c1'], conversations: chats }),
    openConversation: async (id: string) => ({ info: info({ id }), events: [], blocked_reason: null }),
    attachRun: vi.fn(async (_: string, on: never) => { push = on; }),
    ...over,
  });
  const el = await mount(api);
  await waitFor(() => expect(push).toBeTruthy());
  const send = async (...events: unknown[]) => { await act(async () => { push(events.map((e, i) => env('c1', ++seq + i * 0, e)) as never[]); await new Promise((r) => setTimeout(r, 40)); }); };
  let seq = 0;
  await send({ type: 'turn_started', goal: 'g', model: 'qwen38-27b' });
  return { api, el, send };
}
const ask = (id: string, command: string, covers: string | null = 'cargo') => ({ type: 'approval_asked', call_id: id, tool: 'shell', command, folder: '/work', covers });

describe('judge round 2: text and approval', () => {
  it('J3 text typed while a fresh chat starts survives the chat getting its id', async () => {
    const start = deferred<{ conversation: string; session: string; turn: number }>();
    const api = fakeApi({ sendMessage: vi.fn(() => start.promise) });
    const el = await mount(api);
    type(el, 'first'); enter(el); await frame();
    expect(api.sendMessage).toHaveBeenCalledTimes(1);
    type(el, 'my follow-up, half typed');
    await act(async () => start.resolve({ conversation: 'c1', session: 's1', turn: 1 })); await frame();
    console.log('J3 open', JSON.stringify(store.getState().open), 'box:', JSON.stringify(el.value), 'store draft:', JSON.stringify(store.getState().chats.c1?.draft));
    expect(el.value).toBe('my follow-up, half typed');
  });
  it('J5 choosing a folder keeps the text in the box', async () => {
    const api = fakeApi({ bootstrap: async () => boot({ settings: { ...boot().settings, workspace: null } }) });
    const el = await mount(api);
    type(el, 'a long goal'); fireEvent.blur(el);
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Choose a folder to work in' })); }); await frame();
    console.log('J5 box', JSON.stringify(el.value), 'fresh', JSON.stringify(store.getState().fresh));
    expect(el.value).toBe('a long goal');
  });
  it('J6 a queue given back does not repeat text already in the box', async () => {
    const { el, send } = await live();
    type(el, 'queued one'); enter(el);
    type(el, 'abc'); fireEvent.blur(el);
    type(el, 'abc def');
    await send({ type: 'ended', status: 'cancelled', answer: '', stats: {}, elapsed_s: 1, tool_calls: 0, guard_refusals: 0, tokens: 1 }, { type: 'run_closed', saved: true });
    console.log('J6 box', JSON.stringify(el.value));
    expect(el.value).toBe('queued one\n\nabc def');
  });
  it('J13 the buttons stay off after the answer until the question is gone', async () => {
    const { send } = await live();
    await send(ask('k1', 'cargo test'));
    await act(async () => { await new Promise((r) => setTimeout(r, 320)); });
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Reject' })); });
    await frame();
    expect((screen.getByRole('button', { name: 'Allow once' }) as HTMLButtonElement).disabled).toBe(true);
  });
});
describe('judge round 2: banner', () => {
  it('J20 the same failure shown a second time after Close', async () => {
    const api = fakeApi({ sendMessage: vi.fn(async () => { throw 'The folder could not be read.'; }) });
    const el = await mount(api);
    type(el, 'go'); enter(el); await frame();
    expect(screen.getByRole('alert').textContent).toContain('could not be read');
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    expect(el.value).toBe('go');
    enter(el); await frame();
    expect(api.sendMessage).toHaveBeenCalledTimes(2);
    expect(screen.queryByRole('alert')).not.toBeNull();
  });
});
