// @vitest-environment jsdom
// The always-present status line says each thing once, when it happens.
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import '../composer/popoverShim';
import { App } from '../App';
import { fakeApi, info } from './testing';

afterEach(cleanup);
beforeEach(() => {
  localStorage.clear();
  document.documentElement.dataset.platform = 'other';
  window.history.replaceState({}, '', '/?dump=1');
});

const ended = (status: string) => ({ type: 'ended', status, answer: '', stats: {}, elapsed_s: 1, tool_calls: 0, guard_refusals: 0, tokens: 1 });
const ask = { type: 'approval_asked', call_id: 'k1', tool: 'shell', command: 'cargo test', folder: '/w', covers: 'cargo' };

async function setup() {
  const pushes: Record<string, (e: never[]) => void> = {};
  const api = fakeApi(
    { list: [info('a', { title: 'Alpha', workspace: '/w' }), info('b', { title: 'Beta', workspace: '/w' })], running: ['a', 'b'] },
    { attachRun: vi.fn(async (id: string, on: never) => { pushes[id] = on; }) },
  );
  render(<App api={api} />);
  fireEvent.click((await screen.findAllByText('Alpha'))[0]);
  await waitFor(() => expect(pushes.a && pushes.b).toBeTruthy());
  const send = async (id: string, seq: number, event: object) => {
    await act(async () => {
      pushes[id]([{ conversation: id, session: `s${id}`, turn: 1, seq, at: seq, event }] as never[]);
      await new Promise((r) => setTimeout(r, 40));
    });
  };
  await send('a', 1, { type: 'turn_started', goal: 'g', model: 'm' });
  await send('b', 1, { type: 'turn_started', goal: 'g', model: 'm' });
  return { send, line: () => document.querySelector('p.sr-only[role="status"]')?.textContent };
}

describe('the status line', () => {
  it('is always in the page, and empty before anything happens', async () => {
    const { line } = await setup();
    expect(line()).toBe('');
  });

  it('says a question is waiting, then how the run ended', async () => {
    const { send, line } = await setup();
    await send('a', 2, ask);
    expect(line()).toBe('Waiting for your approval');
    await send('a', 3, ended('done'));
    expect(line()).toBe('Done');
    await send('a', 4, { type: 'run_closed', saved: true });
    expect(line()).toBe('Done');
  });

  it('puts the title in front for a chat that is not open', async () => {
    const { send, line } = await setup();
    await send('b', 2, ended('model_error'));
    expect(line()).toBe('Beta: Model error');
  });

  it('says Stopped for a cancelled run', async () => {
    const { send, line } = await setup();
    await send('a', 2, ended('cancelled'));
    expect(line()).toBe('Stopped');
  });
});
