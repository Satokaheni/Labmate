// @vitest-environment jsdom
import './popoverShim';
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ApiProvider } from '../api/context';
import { StoreProvider } from '../state/context';
import type { Store } from '../state/store';
import { Composer } from './Composer';
import { boot, fakeApi, info, type MockedApi } from './fakeApi';

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

const chats = [info({ id: 'c1' }), info({ id: 'c2', title: 'Other', workspace: '/other' })];

async function mount(api: MockedApi) {
  render(
    <ApiProvider api={api}>
      <StoreProvider>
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
const frame = () => act(async () => new Promise((r) => setTimeout(r, 40)));

/** A running chat c1, with its live events pushed by the test. */
async function running() {
  let push!: (e: never[]) => void;
  let seq = 0;
  const api = fakeApi({
    bootstrap: async () => boot({ running: ['c1'], conversations: chats }),
    openConversation: async (id: string) => ({ info: info({ id }), events: [], blocked_reason: null }),
    attachRun: vi.fn(async (_: string, on: never) => {
      push = on;
    }),
  });
  const el = await mount(api);
  await waitFor(() => expect(push).toBeTruthy());
  const send = async (...events: unknown[]) => {
    await act(async () => {
      push(events.map((event) => ({ conversation: 'c1', session: 's1', turn: 1, seq: ++seq, at: 1, event })) as never[]);
      await new Promise((r) => setTimeout(r, 40));
    });
  };
  await send({ type: 'turn_started', goal: 'g', model: 'qwen38-27b' });
  return { api, el, send };
}

describe('nothing hidden, nothing under a second click', () => {
  it('during a run Send keeps its place and Stop is to its left', async () => {
    const { el } = await running();
    type(el, 'more');
    const send = screen.getByRole('button', { name: 'Send' });
    const stop = screen.getByRole('button', { name: 'Stop' });
    expect(stop.compareDocumentPosition(send) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it('a double click on Send during a run queues once and never stops the run', async () => {
    const { api, el } = await running();
    type(el, 'queued thing');
    const send = screen.getByRole('button', { name: 'Send' });
    fireEvent.click(send);
    fireEvent.click(screen.getByRole('button', { name: 'Send' }));
    await frame();
    expect(api.stopRun).not.toHaveBeenCalled();
    expect(document.querySelectorAll('[data-row=queued]').length).toBe(1);
  });

  it('Send is off with an empty box during a run, so a second click does nothing', async () => {
    await running();
    expect((screen.getByRole('button', { name: 'Send' }) as HTMLButtonElement).disabled).toBe(true);
  });
});

describe('the mention and the keys', () => {
  it('Mention a file after a word puts a space before the @, and typing filters', async () => {
    const api = fakeApi({ searchFiles: vi.fn(async (_w: string, q: string) => ['src/lib.rs', 'src/main.rs'].filter((f) => f.includes(q))) });
    const el = await mount(api);
    type(el, 'fix the bug in');
    fireEvent.click(screen.getByRole('button', { name: 'Add to message' }));
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Mention a file' }));
    await frame();
    expect(el.value).toBe('fix the bug in @');
    type(el, `${el.value}l`);
    await frame();
    expect(screen.queryAllByRole('option').length).toBe(1);
  });

  it('a held Enter adds no blank line and sends nothing', async () => {
    const api = fakeApi();
    const el = await mount(api);
    type(el, 'hi');
    const prevented = fireEvent.keyDown(el, { key: 'Enter', repeat: true });
    expect(prevented).toBe(false);
    expect(api.sendMessage).not.toHaveBeenCalled();
  });
});

describe('the banner shows what went wrong', () => {
  it('a settings save that fails is seen, and Close hides it', async () => {
    const api = fakeApi({ saveSettings: vi.fn(async () => Promise.reject('The settings file could not be written.')) });
    await mount(api);
    fireEvent.click(screen.getByRole('button', { name: /^Permission/ }));
    fireEvent.click(await screen.findByRole('menuitemradio', { name: /Read only/ }));
    await waitFor(() => expect(screen.getByRole('alert').textContent).toContain('could not be written'));
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    await waitFor(() => expect(screen.queryByRole('alert')).toBeNull());
  });

  it('a folder dialog that fails is seen with no Retry, and focus goes back to the box', async () => {
    const api = fakeApi({ chooseFolder: vi.fn(async () => Promise.reject('No dialog.')) });
    const el = await mount(api);
    fireEvent.click(screen.getByRole('button', { name: 'Add to message' }));
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Choose workspace' }));
    await waitFor(() => expect(screen.getByRole('alert').textContent).toContain('No dialog.'));
    expect(screen.queryByRole('button', { name: 'Retry' })).toBeNull();
    expect(document.activeElement).toBe(el);
  });
});

describe('before the start is done', () => {
  it('says nothing about the model or the folder', async () => {
    const api = fakeApi({ bootstrap: () => new Promise(() => {}) });
    render(
      <ApiProvider api={api}>
        <StoreProvider>
          <Composer />
        </StoreProvider>
      </ApiProvider>,
    );
    await act(async () => {});
    expect(document.body.textContent).not.toMatch(/No model is ready|Choose a folder/);
  });
});

describe('a new chat with text in the box, and no blur', () => {
  it('newChat() keeps what was typed in the chat it was typed in', async () => {
    const { useStore: useStoreHook } = await import('../state/context');
    let store!: Store;
    function Grab() {
      store = useStoreHook();
      return null;
    }
    const api = fakeApi({ bootstrap: async () => boot({ conversations: chats }) });
    render(
      <ApiProvider api={api}>
        <StoreProvider>
          <Grab />
          <Composer />
        </StoreProvider>
      </ApiProvider>,
    );
    await act(async () => {});
    const el = (await screen.findByRole('textbox', { name: 'Message Labmate' })) as HTMLTextAreaElement;
    await act(async () => store.openChat('c1'));
    await frame();
    type(el, 'typed in c1');
    await act(async () => store.newChat());
    expect(el.value).toBe('');
    expect(store.getState().chats.c1.draft).toBe('typed in c1');
  });
});
