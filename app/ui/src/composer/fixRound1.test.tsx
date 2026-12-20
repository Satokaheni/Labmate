// @vitest-environment jsdom
import './popoverShim';
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ApiProvider } from '../api/context';
import { StoreProvider } from '../state/context';
import { Composer } from './Composer';
import { boot, fakeApi, info, type MockedApi } from './fakeApi';

afterEach(() => { cleanup(); vi.useRealTimers(); });
async function mount(api: MockedApi) {
  render(<ApiProvider api={api}><StoreProvider><Composer /></StoreProvider></ApiProvider>);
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
const ask2 = ask;

describe('fix round 1: one answer, one question', () => {
  it('a second question with the same id and command gets a fresh card, and one click answers it', async () => {
    const { api, send } = await live();
    await send(ask2('k1', 'cargo test'));
    await act(async () => { await new Promise((r) => setTimeout(r, 320)); });
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Allow once' })); });
    await send(answered('k1'), ask2('k1', 'cargo test'));
    expect((screen.getByRole('button', { name: 'Allow once' }) as HTMLButtonElement).disabled).toBe(false);
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Allow once' })); });
    expect(api.answerApproval).toHaveBeenCalledTimes(1);
  });

  it('a second question gets its own 300 ms guard, and focus is not left on the old button', async () => {
    const { send } = await live();
    await send(ask2('k1', 'cargo test'));
    await act(async () => { await new Promise((r) => setTimeout(r, 320)); });
    const first = screen.getByRole('button', { name: 'Allow once' });
    first.focus();
    await send(answered('k1'), ask2('k2', 'rm -rf build', 'rm'));
    expect(document.activeElement).not.toBe(first);
    expect((screen.getByRole('button', { name: 'Allow once' }) as HTMLButtonElement).disabled).toBe(false);
  });
});

describe('fix round 1: the card shows what it is', () => {
  it('names the kind above the command and puts Allow once in the accent colour', async () => {
    const { send } = await live();
    await send(ask2('k1', 'cargo test', 'cargo'));
    const dialog = screen.getByRole('alertdialog');
    expect(dialog.textContent).toContain('Shell command');
    expect(screen.getByRole('button', { name: 'Allow once' }).className).toContain('buttonPrimary');
    expect(screen.getByRole('button', { name: /Always allow/ }).className).not.toContain('buttonPrimary');
  });

  it('says how many lines there are when the box really scrolls', async () => {
    // jsdom has no layout: the box is measured as scrolling.
    const sh = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'scrollHeight');
    const ch = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'clientHeight');
    Object.defineProperty(HTMLElement.prototype, 'scrollHeight', { configurable: true, get: () => 400 });
    Object.defineProperty(HTMLElement.prototype, 'clientHeight', { configurable: true, get: () => 200 });
    const { send } = await live();
    const command = Array.from({ length: 14 }, (_, i) => `echo ${i + 1}`).join('\n');
    await send(ask2('k1', command));
    expect(screen.getByText('14 lines, scroll to read them all')).toBeTruthy();
    if (sh) Object.defineProperty(HTMLElement.prototype, 'scrollHeight', sh);
    if (ch) Object.defineProperty(HTMLElement.prototype, 'clientHeight', ch);
  });

  it('shows the warning line when the command has hidden characters', async () => {
    const { send } = await live();
    await send(ask2('k1', 'echo \u202Eok'));
    expect(screen.getByText('This command has hidden characters.')).toBeTruthy();
    expect(screen.getByTestId('command').textContent).toContain('⟨U+202E⟩');
  });

  it('says every command in a comma list, not in spaces', async () => {
    const { send } = await live();
    await send(ask2('k1', 'rm -rf build', 'cargo, rm, curl'));
    expect(screen.getByRole('button', { name: /Always allow/ }).textContent).toContain('any cargo, rm or curl command in this chat');
  });
});

describe('fix round 1: keys and the picker', () => {
  it('Esc twice stops a run even when focus is on the page, not the box', async () => {
    const { api } = await live();
    (document.activeElement as HTMLElement | null)?.blur?.();
    fireEvent.keyDown(window, { key: 'Escape' });
    fireEvent.keyDown(window, { key: 'Escape' });
    await frame();
    expect(api.stopRun).toHaveBeenCalledTimes(1);
  });

  it('Enter does not pick from an older list while the new results are still coming', async () => {
    const second = deferred<string[]>();
    let n = 0;
    const api = fakeApi({ searchFiles: vi.fn(() => (++n === 1 ? Promise.resolve(['secrets/prod.env']) : second.promise)) });
    const el = await mount(api);
    type(el, '@prod');
    await waitFor(() => expect(screen.getAllByRole('option').length).toBe(1));
    type(el, '@readme');
    await frame();
    expect(screen.queryAllByRole('option').length).toBe(0);
    enter(el);
    expect(el.value).toBe('@readme');
    expect(api.sendMessage).not.toHaveBeenCalled();
  });

  it('Mention a file puts an @ at the caret, and a path with a space is quoted', async () => {
    const api = fakeApi({ searchFiles: vi.fn(async () => ['notes/my plan.md']) });
    const el = await mount(api);
    type(el, 'read it');
    fireEvent.click(screen.getByRole('button', { name: 'Add to message' }));
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Mention a file' }));
    expect(el.value).toBe('read it @');
    const option = await screen.findByRole('option', { name: 'notes/my plan.md' });
    fireEvent.click(option);
    expect(el.value).toBe('read it @"notes/my plan.md" ');
  });

  it('a stopped picker leaves no doubled text when the caret moved before the @', async () => {
    const api = fakeApi();
    const el = await mount(api);
    type(el, 'hello @li');
    await waitFor(() => expect(screen.getAllByRole('option').length).toBe(2));
    el.setSelectionRange(0, 0);
    enter(el);
    expect(el.value).toBe('hello @li');
  });
});
