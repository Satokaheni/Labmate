// @vitest-environment jsdom
import { render, screen, waitFor } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { ApiProvider } from '../api/context';
import { createReplayApi } from '../api/replay';
import { StoreProvider } from './context';
import { useChatList, useOpenChat } from './hooks';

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
