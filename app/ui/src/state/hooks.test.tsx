// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { ApiProvider } from '../api/context';
import { createReplayApi } from '../api/replay';
import { StoreProvider } from './context';
import { useChatList, useFreshChats, useOpenChat } from './hooks';
import { useStore } from './context';
import type { Store } from './model';
import { StartNotice } from '../App';

afterEach(cleanup);

function Probe() {
  const list = useChatList();
  const open = useOpenChat();
  return (
    <div>
      <span data-testid="count">{list.length}</span>
      <span data-testid="open">{open.kind}</span>
    </div>
  );
}

describe('the store in the view', () => {
  it('a plain browser shows every recorded run as a chat, and opens a new chat', async () => {
    const api = createReplayApi({ spec: null, wait: async () => {} });
    render(
      <ApiProvider api={api}>
        <StoreProvider>
          <Probe />
        </StoreProvider>
      </ApiProvider>,
    );
    await waitFor(() => expect(screen.getByTestId('count').textContent).toBe('7'));
    expect(screen.getByTestId('open').textContent).toBe('fresh');
  });
});

describe('a start that fails', () => {
  it('says why, and trying again starts the store', async () => {
    const real = createReplayApi({ spec: null, wait: async () => {} });
    let boots = 0;
    const api = { ...real, bootstrap: async () => (boots++ === 0 ? Promise.reject(new Error('The engine is not answering.')) : real.bootstrap()) };
    render(
      <ApiProvider api={api}>
        <StoreProvider>
          <StartNotice />
          <Probe />
        </StoreProvider>
      </ApiProvider>,
    );
    const alert = await screen.findByRole('alert');
    expect(alert.textContent).toContain('The engine is not answering.');
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    await waitFor(() => expect(screen.queryByRole('alert')).toBeNull());
    await waitFor(() => expect(screen.getByTestId('count').textContent).toBe('7'));
  });
});

describe('kept fresh chats in the view', () => {
  it('a fresh chat with a draft is listed once the user leaves it; an empty one is not', async () => {
    let store: Store | null = null;
    function Grab() {
      store = useStore();
      return null;
    }
    function Kept() {
      const kept = useFreshChats();
      return <span data-testid="kept">{kept.map((f) => f.workspace).join(',')}</span>;
    }
    const api = createReplayApi({ spec: null, wait: async () => {} });
    render(
      <ApiProvider api={api}>
        <StoreProvider>
          <Grab />
          <Kept />
        </StoreProvider>
      </ApiProvider>,
    );
    await waitFor(() => expect(store).not.toBeNull());
    act(() => {
      store!.newChat('/work');
      store!.setDraft('half typed');
      store!.newChat('/other');
      store!.newChat('/empty');
    });
    expect(screen.getByTestId('kept').textContent).toBe('/work');
  });
});

describe('kept fresh chats order', () => {
  it('the newest kept fresh chat is listed first', async () => {
    let store: Store | null = null;
    function Grab() {
      store = useStore();
      return null;
    }
    function Order() {
      const kept = useFreshChats();
      return <span data-testid="order">{kept.map((f) => f.workspace).join(',')}</span>;
    }
    const api = createReplayApi({ spec: null, wait: async () => {} });
    render(
      <ApiProvider api={api}>
        <StoreProvider>
          <Grab />
          <Order />
        </StoreProvider>
      </ApiProvider>,
    );
    await waitFor(() => expect(store).not.toBeNull());
    act(() => {
      store!.newChat('/a');
      store!.setDraft('one');
      store!.newChat('/b');
      store!.setDraft('two');
      store!.newChat('/c');
    });
    expect(screen.getByTestId('order').textContent).toBe('/b,/a');
  });
});
