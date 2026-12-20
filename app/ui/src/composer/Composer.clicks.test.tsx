// @vitest-environment jsdom
// Nothing that does something else lands under the second click of a double click, and Enter in an
// empty box adds no blank line.
import './popoverShim';
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ApiProvider } from '../api/context';
import { StoreProvider } from '../state/context';
import { Composer } from './Composer';
import { boot, fakeApi, info } from './fakeApi';

afterEach(cleanup);

async function runningChat() {
  let push!: (e: never[]) => void;
  const api = fakeApi({
    bootstrap: async () => boot({ running: ['c1'], conversations: [info({ id: 'c1' })] }),
    openConversation: async (id: string) => ({ info: info({ id }), events: [], blocked_reason: null, unsaved: [] }),
    attachRun: vi.fn(async (_: string, on: never) => {
      push = on;
    }),
  });
  render(
    <ApiProvider api={api}>
      <StoreProvider>
        <Composer />
      </StoreProvider>
    </ApiProvider>,
  );
  await act(async () => {});
  await waitFor(() => expect(push).toBeTruthy());
  await act(async () => {
    push([{ conversation: 'c1', session: 's1', turn: 1, seq: 1, at: 1, event: { type: 'turn_started', goal: 'g', model: 'm' } }] as never[]);
    await new Promise((r) => setTimeout(r, 40));
  });
  return { api, el: screen.getByRole('textbox', { name: 'Message Labmate' }) as HTMLTextAreaElement };
}

describe('second clicks', () => {
  it('the second click of a double click on Stop does nothing', async () => {
    const { api } = await runningChat();
    fireEvent.click(screen.getByRole('button', { name: 'Stop' }), { detail: 1 });
    fireEvent.click(screen.getByRole('button', { name: 'Stop' }), { detail: 2 });
    await waitFor(() => expect(api.stopRun).toHaveBeenCalledTimes(1));
  });

  it('the second click on a queued message\'s × removes nothing more', async () => {
    const { el } = await runningChat();
    for (const t of ['one', 'two']) {
      el.value = t;
      fireEvent.input(el);
      fireEvent.keyDown(el, { key: 'Enter' });
    }
    await act(async () => {});
    const first = screen.getAllByRole('button', { name: /Remove queued message/ })[0];
    fireEvent.click(first, { detail: 1 });
    fireEvent.click(screen.getAllByRole('button', { name: /Remove queued message/ })[0], { detail: 2 });
    expect(screen.getAllByRole('button', { name: /Remove queued message/ })).toHaveLength(1);
  });

  it('the second click of a double click that lands on Send sends nothing', async () => {
    const { el } = await runningChat();
    el.value = 'half a thought';
    fireEvent.input(el);
    fireEvent.click(screen.getByRole('button', { name: 'Send' }), { detail: 2 });
    await act(async () => {});
    expect(screen.queryAllByRole('button', { name: /Remove queued message/ })).toHaveLength(0);
    fireEvent.click(screen.getByRole('button', { name: 'Send' }), { detail: 1 });
    await act(async () => {});
    expect(screen.getAllByRole('button', { name: /Remove queued message/ })).toHaveLength(1);
  });
});

describe('Enter in an empty box', () => {
  it('is taken: no blank line, nothing sent', async () => {
    const { api, el } = await runningChat();
    const notPrevented = fireEvent.keyDown(el, { key: 'Enter' });
    expect(notPrevented).toBe(false);
    expect(api.sendMessage).not.toHaveBeenCalled();
    expect(fireEvent.keyDown(el, { key: 'Enter', shiftKey: true })).toBe(true);
  });
});
