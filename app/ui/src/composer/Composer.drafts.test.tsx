// @vitest-environment jsdom
import './popoverShim';
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ApiProvider } from '../api/context';
import { StoreProvider, useStore } from '../state/context';
import type { Store } from '../state/store';
import type { Chat } from '../state/types';
import { Column } from '../shell/ChatColumn';
import { Composer } from './Composer';
import { boot, fakeApi, info, type MockedApi } from './fakeApi';

const drawn = vi.hoisted(() => ({ count: 0 }));
vi.mock('../chat/ChatView', async (orig) => {
  const mod = await orig<typeof import('../chat/ChatView')>();
  const Counted = (props: Parameters<typeof mod.ChatView>[0]) => {
    drawn.count++;
    return <mod.ChatView {...props} />;
  };
  return { ...mod, ChatView: Counted };
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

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
function deferred<T>() {
  let resolve!: (v: T) => void;
  const promise = new Promise<T>((r) => (resolve = r));
  return { promise, resolve };
}

describe('the draft is the store draft', () => {
  it('text typed in one chat stays there when the chat changes, with no blur', async () => {
    const api = fakeApi({ bootstrap: async () => boot({ conversations: chats }) });
    const el = await mount(api);
    await act(async () => store.openChat('c1'));
    type(el, 'draft one');
    await act(async () => store.openChat('c2'));
    expect(el.value).toBe('');
    await act(async () => store.openChat('c1'));
    expect(el.value).toBe('draft one');
  });

  it('a send goes to the chat it was pressed in, even when the chat changes during the model check', async () => {
    const check = deferred<{ answers: boolean; detail: string }>();
    const api = fakeApi({ bootstrap: async () => boot({ conversations: chats }), checkModel: vi.fn(() => check.promise) });
    const el = await mount(api);
    await act(async () => store.openChat('c1'));
    type(el, 'to chat one');
    enter(el);
    await act(async () => store.openChat('c2'));
    await act(async () => check.resolve({ answers: true, detail: 'Answers.' }));
    await waitFor(() => expect(api.sendMessage).toHaveBeenCalledTimes(1));
    expect(api.sendMessage.mock.calls[0][0]).toMatchObject({ conversation: 'c1', goal: 'to chat one' });
  });

  it('text typed during the model check stays in the box; only the sent text leaves it', async () => {
    const check = deferred<{ answers: boolean; detail: string }>();
    const api = fakeApi({ checkModel: vi.fn(() => check.promise) });
    const el = await mount(api);
    type(el, 'first');
    enter(el);
    type(el, 'second half');
    await act(async () => check.resolve({ answers: true, detail: 'Answers.' }));
    await waitFor(() => expect(api.sendMessage).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(el.value).toBe('second half'));
  });

  it('a model that does not answer keeps the text on its own chat only', async () => {
    const api = fakeApi({
      bootstrap: async () => boot({ conversations: chats }),
      checkModel: vi.fn(async () => ({ answers: false, detail: 'Not answering.' })),
    });
    const el = await mount(api);
    await act(async () => store.openChat('c1'));
    type(el, 'stays');
    enter(el);
    await waitFor(() => expect(screen.getByRole('alert').textContent).toContain('Not answering.'));
    await act(async () => store.openChat('c2'));
    expect(screen.queryByRole('alert')).toBeNull();
    await act(async () => store.openChat('c1'));
    expect(screen.getByRole('alert').textContent).toContain('Not answering.');
    expect(el.value).toBe('stays');
  });
});

describe('the folder and the model', () => {
  it('a chosen folder for a fresh chat is saved as the default', async () => {
    const api = fakeApi({ chooseFolder: vi.fn(async () => '/new/place') });
    await mount(api);
    fireEvent.click(screen.getByRole('button', { name: 'Add to message' }));
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Choose workspace' }));
    await waitFor(() => expect(api.saveSettings).toHaveBeenCalledWith(expect.objectContaining({ workspace: '/new/place' })));
  });

  it('with no usable model, the box says so in plain words and Send is off', async () => {
    const api = fakeApi({
      bootstrap: async () => boot({ config: { state: 'ready', dir: '/cfg', models: [], default_model: '', default_mode: 'workspace-write' } as never }),
    });
    const el = await mount(api);
    type(el, 'hello');
    expect(screen.getByText(/No model is ready to use/)).toBeTruthy();
    expect((screen.getByRole('button', { name: 'Send' }) as HTMLButtonElement).disabled).toBe(true);
    enter(el);
    expect(api.sendMessage).not.toHaveBeenCalled();
  });
});

describe('the picker and the card', () => {
  it('the first result is highlighted as soon as results arrive', async () => {
    const api = fakeApi({ searchFiles: vi.fn(async () => ['notes/a.md', 'notes/b.md']) });
    const el = await mount(api);
    type(el, 'see @no');
    const options = await screen.findAllByRole('option');
    expect(options[0].getAttribute('aria-selected')).toBe('true');
    expect(options[1].getAttribute('aria-selected')).toBe('false');
    expect(el.value).toBe('see @no');
  });
});

describe('the chat column does not draw again while typing', () => {
  it('typing into the box leaves the column alone; a change in the chat draws it again', () => {
    const base: Chat = { id: 'c1', turns: [], running: false, unread: false, errorUnseen: false, queue: [], draft: '', pending: null, error: null, retry: false, blockedReason: null };
    const { rerender } = render(<Column chat={base} />);
    expect(drawn.count).toBe(1);
    rerender(<Column chat={{ ...base, draft: 'typing', queue: [{ text: 'later', run: { model: 'm', turn_budget: null, mode: 'workspace-write' } }], error: 'x', retry: true, unread: true }} />);
    expect(drawn.count).toBe(1);
    rerender(<Column chat={{ ...base, running: true }} />);
    expect(drawn.count).toBe(2);
    cleanup();
  });
});

describe('the banner', () => {
  it('a failed send offers Retry, and Close clears the error', async () => {
    const api = fakeApi({ sendMessage: vi.fn(async () => Promise.reject(new Error('The engine did not take it.'))) });
    const el = await mount(api);
    type(el, 'try me');
    enter(el);
    await waitFor(() => expect(screen.getByRole('alert').textContent).toContain('The engine did not take it.'));
    expect(screen.getByRole('button', { name: 'Retry' })).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    await waitFor(() => expect(screen.queryByRole('alert')).toBeNull());
  });

  it('a failed stop shows its error with no Retry, since trying again makes no sense', async () => {
    let push!: (e: never[]) => void;
    const api = fakeApi({
      bootstrap: async () => boot({ running: ['c1'], conversations: chats }),
      openConversation: async (id: string) => ({ info: info({ id }), events: [], blocked_reason: null }),
      attachRun: vi.fn(async (_: string, on: never) => {
        push = on;
      }),
      stopRun: vi.fn(async () => Promise.reject(new Error('Could not stop the run.'))),
    });
    await mount(api);
    await waitFor(() => expect(push).toBeTruthy());
    await act(async () => store.openChat('c1'));
    fireEvent.click(await screen.findByRole('button', { name: 'Stop' }));
    await waitFor(() => expect(screen.getByRole('alert').textContent).toContain('Could not stop the run.'));
    expect(screen.queryByRole('button', { name: 'Retry' })).toBeNull();
  });
});
