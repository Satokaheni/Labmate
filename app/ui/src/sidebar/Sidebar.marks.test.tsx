// @vitest-environment jsdom
// What a row, a folded group and the collapsed rail say about the chats in them.
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import '../composer/popoverShim';
import { App } from '../App';
import { fakeApi, info } from '../shell/testing';
import type { Store } from '../state/model';
import type { OnEvents } from '../api/types';

afterEach(cleanup);
beforeEach(() => {
  localStorage.clear();
  document.documentElement.dataset.platform = 'other';
  window.history.replaceState({}, '', '/?dump=1');
});

const storeOf = () => (window as unknown as { labmateStore: Store }).labmateStore;

/** An engine with c1 and c2 listed, and c2 running: the test pushes c2's events. */
function waitingEngine() {
  const live: { push: OnEvents | null } = { push: null };
  let seq = 0;
  const api = fakeApi(
    { list: [info('c1', { title: 'Quiet' }), info('c2', { title: 'Busy' })], running: ['c2'] },
    { attachRun: async (_id: string, on: OnEvents) => void (live.push = on) },
  );
  const send = async (...events: unknown[]) =>
    act(async () => {
      live.push!(events.map((event) => ({ conversation: 'c2', session: 's1', turn: 1, seq: ++seq, at: 1, event })) as never);
      await new Promise((r) => setTimeout(r, 40));
    });
  const ask = () =>
    send(
      { type: 'turn_started', goal: 'g', workspace: '/work/api', model: 'm1', permission_mode: 'workspace-write' },
      { type: 'approval_asked', call_id: 'a', tool: 'shell', command: 'ls', folder: '/work/api', covers: null },
    );
  return { api, live, send, ask };
}

describe('a chat that waits for an answer', () => {
  it('shows a warning dot in place of the spinner, named "Waiting for your answer"', async () => {
    const w = waitingEngine();
    render(<App api={w.api} />);
    await screen.findAllByText('Busy');
    await waitFor(() => expect(w.live.push).not.toBeNull());
    const row = () => document.querySelector('.sidebar-list button[title="Busy"]') as HTMLElement;
    expect(row().querySelector('[aria-label="Running"]')).not.toBeNull();
    await w.ask();
    await waitFor(() => expect(row().querySelector('[aria-label="Waiting for your answer"]')).not.toBeNull());
    expect(row().querySelector('[aria-label="Running"]')).toBeNull();
    expect(row().querySelector('[title="Waiting for your answer"]')).not.toBeNull();
  });

  it('also on a folded group\'s head, and on the collapsed rail', async () => {
    const w = waitingEngine();
    render(<App api={w.api} />);
    await screen.findAllByText('Busy');
    await waitFor(() => expect(w.live.push).not.toBeNull());
    await w.ask();
    fireEvent.click(document.querySelector('.group-head') as HTMLElement);
    const head = document.querySelector('.group-head') as HTMLElement;
    await waitFor(() => expect(head.querySelector('[aria-label="Waiting for your answer"]')).not.toBeNull());
    fireEvent.click(screen.getByRole('button', { name: 'Hide sidebar' }));
    const rail = document.querySelector('.sidebar[data-rail="true"]') as HTMLElement;
    await waitFor(() => expect(rail.querySelector('[aria-label="Waiting for your answer"]')).not.toBeNull());
  });

  it('goes away when the question is over', async () => {
    const w = waitingEngine();
    render(<App api={w.api} />);
    await screen.findAllByText('Busy');
    await waitFor(() => expect(w.live.push).not.toBeNull());
    await w.ask();
    await w.send({ type: 'approval_answered', call_id: 'a', answer: 'allow_once', waited_ms: 1 });
    await waitFor(() => expect(document.querySelector('[aria-label="Waiting for your answer"]')).toBeNull());
    expect(document.querySelector('[aria-label="Running"]')).not.toBeNull();
  });
});

describe('a chat with an error the user has not seen', () => {
  it('has a mark on its row until it is opened', async () => {
    render(<App api={fakeApi({ list: [info('c1', { title: 'Quiet' }), info('c2', { title: 'Other' })] })} />);
    await screen.findAllByText('Quiet');
    await act(async () => storeOf().failSend({ kind: 'chat', id: 'c1' }, 'Not answering.'));
    const row = () => document.querySelector('.sidebar-list button[title="Quiet"]') as HTMLElement;
    expect(row().querySelector('[aria-label="Has an error you have not seen"]')).not.toBeNull();
    fireEvent.click(row());
    await waitFor(() => expect(row().querySelector('[aria-label="Has an error you have not seen"]')).toBeNull());
  });
});

describe('a new chat that could not be sent', () => {
  it('is on the collapsed rail as an error mark', async () => {
    render(<App api={fakeApi({ list: [info('c1', { title: 'Quiet' })] })} />);
    await screen.findAllByText('Quiet');
    fireEvent.click(screen.getByRole('button', { name: 'Hide sidebar' }));
    const rail = document.querySelector('.sidebar[data-rail="true"]') as HTMLElement;
    await act(async () => {
      storeOf().newChat('/w');
      const to = storeOf().getState().open;
      storeOf().setDraft('hello');
      storeOf().failSend(to, 'Not answering.');
    });
    // The open chat is the one that failed, so it is seen; another chat is open when the mark counts.
    await act(async () => storeOf().openChat('c1'));
    await waitFor(() => expect(rail.querySelector('[aria-label="Has an error you have not seen"]')).not.toBeNull());
  });
});
