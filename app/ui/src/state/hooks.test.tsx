// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { ApiProvider } from '../api/context';
import { createReplayApi } from '../api/replay';
import { StoreProvider } from './context';
import { useChatList, useOpenChat } from './hooks';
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
