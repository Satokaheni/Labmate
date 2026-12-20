// @vitest-environment jsdom
// A streaming answer changes the chat many times a second. The input box and the header draw nothing
// of it, so they must not be drawn again for it.
import './popoverShim';
import { Profiler } from 'react';
import { act, cleanup, render, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ApiProvider } from '../api/context';
import { StoreProvider } from '../state/context';
import { Header } from '../shell/Header';
import { Composer } from './Composer';
import { boot, fakeApi, info } from './fakeApi';

afterEach(cleanup);

describe('renders while an answer streams', () => {
  it('the input box and the header are not drawn again for each text piece', async () => {
    let push!: (e: never[]) => void;
    const api = fakeApi({
      bootstrap: async () => boot({ running: ['c1'], conversations: [info({ id: 'c1' })] }),
      openConversation: async (id: string) => ({ info: info({ id }), events: [], blocked_reason: null, unsaved: [] }),
      attachRun: vi.fn(async (_: string, on: never) => {
        push = on;
      }),
    });
    const counts = { composer: 0, header: 0 };
    render(
      <ApiProvider api={api}>
        <StoreProvider>
          <Profiler id="header" onRender={() => counts.header++}>
            <Header narrow={false} onOpenDrawer={() => {}} />
          </Profiler>
          <Profiler id="composer" onRender={() => counts.composer++}>
            <Composer />
          </Profiler>
        </StoreProvider>
      </ApiProvider>,
    );
    await waitFor(() => expect(push).toBeTruthy());
    const ev = (seq: number, event: object) => ({ conversation: 'c1', session: 's1', turn: 1, seq, at: seq, event });
    await act(async () => {
      push([ev(1, { type: 'turn_started', goal: 'g', model: 'm' })] as never[]);
      await new Promise((r) => setTimeout(r, 60));
    });
    const before = { ...counts };
    for (let i = 0; i < 12; i++) {
      await act(async () => {
        push([ev(2 + i, { type: 'text_delta', text: `piece ${i} ` })] as never[]);
        await new Promise((r) => setTimeout(r, 30));
      });
    }
    expect(counts.composer - before.composer).toBe(0);
    expect(counts.header - before.header).toBe(0);
  });
});
