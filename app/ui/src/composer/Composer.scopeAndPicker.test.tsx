// @vitest-environment jsdom
import './popoverShim';
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { App } from '../App';
import { ApiProvider } from '../api/context';
import { StoreProvider, useStore } from '../state/context';
import type { Store } from '../state/store';
import { Composer } from './Composer';
import { coversText } from './labels';
import { boot, fakeApi, info, type MockedApi } from './fakeApi';

afterEach(() => { cleanup(); vi.useRealTimers(); });
let store: Store = undefined as unknown as Store;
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
const answered = (id: string) => ({ type: 'approval_answered', call_id: id, answer: 'once', waited_ms: 5 });
describe('approval', () => {
  it('J10 a second question in the same batch gets its own 300 ms', async () => {
    const { api, send } = await live();
    await send(ask('k1', 'cargo test'));
    await act(async () => { await new Promise((r) => setTimeout(r, 320)); });
    const first = screen.getByRole('button', { name: 'Allow once' });
    first.focus();
    await act(async () => { fireEvent.click(first); });
    expect(api.answerApproval).toHaveBeenCalledTimes(1);
    await send(answered('k1'), ask('k2', 'rm -rf build', 'rm'));
    expect(screen.getByTestId('command').textContent).toBe('rm -rf build');
    const second = screen.getByRole('button', { name: 'Allow once' });

    await act(async () => { fireEvent.click(second); });

    expect(api.answerApproval).toHaveBeenCalledTimes(1);
  });
  it('J11 the same, with one call id used for two commands', async () => {
    const { api, send } = await live();
    await send(ask('k1', 'cargo test'));
    await act(async () => { await new Promise((r) => setTimeout(r, 320)); });
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Allow once' })); });
    await send(answered('k1'), ask('k1', 'rm -rf build', 'rm'));
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Allow once' })); });

    expect(api.answerApproval).toHaveBeenCalledTimes(1);
  });
  it('J14 the scope text for what the engine really sends', () => {
    expect(coversText('shell', 'cargo, grep')).toBe('any cargo or grep command in this chat');
    });
  it('J14b three words', () => { expect(coversText('shell', 'cargo, grep, ls')).toBe('any cargo, grep or ls command in this chat'); });
  it('J14c a first word with a space', () => {  expect(coversText('shell', 'my tool')).toBe('any my tool command in this chat'); });
  it('J15 hidden characters are visible on the card', async () => {
    const { send } = await live();
    await send(ask('k1', 'echo \u202Efr- mr\u202C \u200B ok'));
    expect(/[\u202A-\u202E\u200B-\u200F\u2066-\u2069]/.test(screen.getByTestId('command').textContent ?? '')).toBe(false);
  });
});
describe('keys, picker, menus', () => {
  it('J22 an input method Enter does not pick a file', async () => {
    const api = fakeApi();
    const el = await mount(api);
    type(el, '@にほ'); await waitFor(() => expect(screen.getAllByRole('option').length).toBe(2));
    enter(el, { keyCode: 229, isComposing: true });
    expect(el.value).toBe('@にほ');
  });
  it('J23 Esc held down, or pressed while composing, does not stop the run', async () => {
    const { api, el } = await live();
    fireEvent.keyDown(el, { key: 'Escape' });
    fireEvent.keyDown(el, { key: 'Escape', repeat: true });
    await frame();
    expect(api.stopRun).toHaveBeenCalledTimes(0);
  });
  it('J23b composing', async () => {
    const { api, el } = await live();
    fireEvent.keyDown(el, { key: 'Escape', isComposing: true, keyCode: 229 });
    fireEvent.keyDown(el, { key: 'Escape', isComposing: true, keyCode: 229 });
    await frame();
    expect(api.stopRun).toHaveBeenCalledTimes(0);
  });
  it('J24 Enter right after "@" never picks a file from an older search', async () => {
    const second = deferred<string[]>();
    let n = 0;
    const api = fakeApi({ searchFiles: vi.fn(() => (++n === 1 ? Promise.resolve(['secrets/prod.env']) : second.promise)) });
    const el = await mount(api);
    type(el, '@prod'); await waitFor(() => expect(screen.getAllByRole('option').length).toBe(1));
    fireEvent.keyDown(el, { key: 'Escape' });
    type(el, 'read @readme'); await act(async () => {});
    enter(el);

    expect(el.value).not.toContain('prod.env');
  });
  it('R80 a macOS screenshot name goes into the box as it is, in quotes', async () => {
    const shot = 'Screenshot 2026-12-19 at 8.41.02\u202FPM.png';
    const el = await mount(fakeApi({ searchFiles: vi.fn(async () => [shot]) }));
    type(el, 'look at @Screen');
    await waitFor(() => expect(screen.getAllByRole('option').length).toBe(1));
    fireEvent.click(screen.getByRole('option'));
    expect(el.value).toBe(`look at @"${shot}" `);
  });
  it('J25 + Mention a file: a keyboard user lands in the list, or in the box', async () => {
    const api = fakeApi();
    const el = await mount(api);
    el.focus();
    const plus = screen.getByRole('button', { name: 'Add to message' }); plus.focus(); fireEvent.click(plus);
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Mention a file' }));
    await waitFor(() => expect(screen.getAllByRole('option').length).toBe(2)); await frame();

    expect(document.activeElement?.getAttribute('role') === 'option' || document.activeElement === el).toBe(true);
  });
  it('J26 the model menu says when a choice applies during a run', async () => {
    await live();
    fireEvent.click(screen.getByRole('button', { name: 'qwen38-27b' }));
    expect(screen.queryByText('Applies to your next message')).not.toBeNull();
  });
});
void App; void Composer; void (store as unknown);
