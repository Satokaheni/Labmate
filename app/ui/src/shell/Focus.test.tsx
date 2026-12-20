// @vitest-environment jsdom
// One rule for where the focus goes: the box gets it when the window is ready, when the open chat
// changes, when the approval card goes, after a rename and after a click on Send, unless the user has
// moved into another field, a menu or a dialog, or chose a sidebar row with the keyboard.
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import '../composer/popoverShim';
import { App } from '../App';
import type { OnEvents } from '../api/types';
import { fakeApi, info } from './testing';
import type { Store } from '../state/model';

afterEach(cleanup);
beforeEach(() => {
  localStorage.clear();
  document.documentElement.dataset.platform = 'other';
  window.history.replaceState({}, '', '/?dump=1');
});

const storeOf = () => (window as unknown as { labmateStore: Store }).labmateStore;
const two = () => [info('a', { title: 'Alpha', workspace: '/w' }), info('b', { title: 'Beta', workspace: '/w' })];
const box = () => screen.getByRole('textbox', { name: 'Message Labmate' });
const row = (title: string) => document.querySelector(`.sidebar-list button[title="${title}"]`) as HTMLElement;

describe('the box takes the focus', () => {
  it('when the window is ready', async () => {
    render(<App api={fakeApi({ list: two() })} />);
    await screen.findByText('Alpha');
    await waitFor(() => expect(document.activeElement).toBe(box()));
  });

  it('after a click on New chat, and after a click on a row', async () => {
    render(<App api={fakeApi({ list: two() })} />);
    await screen.findByText('Alpha');
    fireEvent.pointerDown(row('Alpha'));
    row('Alpha').focus();
    fireEvent.click(row('Alpha'), { detail: 1 });
    await waitFor(() => expect(storeOf().getState().open).toEqual({ kind: 'chat', id: 'a' }));
    await waitFor(() => expect(document.activeElement).toBe(box()));
    const add = screen.getByRole('button', { name: 'New chat' });
    fireEvent.pointerDown(add);
    add.focus();
    fireEvent.click(add, { detail: 1 });
    await waitFor(() => expect(document.activeElement).toBe(box()));
  });

  it('after a click on Send', async () => {
    render(<App api={fakeApi({ list: two(), workspace: '/w' })} />);
    await screen.findByText('Alpha');
    const el = box() as HTMLTextAreaElement;
    el.value = 'hello';
    fireEvent.input(el);
    const send = screen.getByRole('button', { name: 'Send' });
    fireEvent.pointerDown(send);
    send.focus();
    fireEvent.click(send, { detail: 1 });
    await waitFor(() => expect(document.activeElement).toBe(box()));
  });

  it('after a rename saved with Enter', async () => {
    render(<App api={fakeApi({ list: two() })} />);
    fireEvent.click(await screen.findByText('Alpha'));
    await waitFor(() => expect(storeOf().getState().open).toEqual({ kind: 'chat', id: 'a' }));
    fireEvent.click(screen.getByRole('button', { name: 'Chat menu' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Rename' }));
    const field = screen.getByRole('textbox', { name: 'Chat title' });
    fireEvent.change(field, { target: { value: 'Alpha 2' } });
    fireEvent.keyDown(field, { key: 'Enter' });
    await waitFor(() => expect(screen.queryByRole('textbox', { name: 'Chat title' })).toBeNull());
    await waitFor(() => expect(document.activeElement).toBe(box()));
  });

  it('when the approval card goes', async () => {
    let push!: OnEvents;
    const api = fakeApi({ list: two(), running: ['a'] }, { attachRun: async (_id: string, on: OnEvents) => void (push = on) });
    render(<App api={api} />);
    await waitFor(() => expect(push).toBeTruthy());
    let seq = 0;
    const send = (...events: unknown[]) =>
      act(async () => {
        push(events.map((event) => ({ conversation: 'a', session: 's1', turn: 1, seq: ++seq, at: 1, event })) as never);
        await new Promise((r) => setTimeout(r, 40));
      });
    await send(
      { type: 'turn_started', goal: 'g', workspace: '/w', model: 'm1', permission_mode: 'workspace-write' },
      { type: 'approval_asked', call_id: 'x', tool: 'shell', command: 'ls', folder: '/w', covers: null },
    );
    await screen.findByRole('alertdialog');
    (document.activeElement as HTMLElement | null)?.blur();
    await send({ type: 'approval_answered', call_id: 'x', answer: 'allow_once', waited_ms: 1 });
    await waitFor(() => expect(document.activeElement).toBe(box()));
  });
});

describe('the box does not take the focus', () => {
  it('from a field the user moved into', async () => {
    render(<App api={fakeApi({ list: two() })} />);
    await screen.findByText('Alpha');
    const search = screen.getByRole('searchbox');
    search.focus();
    act(() => storeOf().openChat('a'));
    await act(async () => new Promise((r) => setTimeout(r, 30)));
    expect(document.activeElement).toBe(search);
  });

  it('from a row chosen with the keyboard', async () => {
    render(<App api={fakeApi({ list: two() })} />);
    await screen.findByText('Alpha');
    row('Alpha').focus();
    fireEvent.keyDown(row('Alpha'), { key: 'Enter' });
    fireEvent.click(row('Alpha'), { detail: 0 });
    await waitFor(() => expect(storeOf().getState().open).toEqual({ kind: 'chat', id: 'a' }));
    await act(async () => new Promise((r) => setTimeout(r, 30)));
    expect(document.activeElement).toBe(row('Alpha'));
  });

  it('from inside a dialog', async () => {
    render(<App api={fakeApi({ list: two() })} />);
    fireEvent.click(await screen.findByText('Alpha'));
    await waitFor(() => expect(storeOf().getState().open).toEqual({ kind: 'chat', id: 'a' }));
    fireEvent.click(screen.getByRole('button', { name: 'Chat menu' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Delete' }));
    const inside = await screen.findByRole('button', { name: 'Cancel' });
    inside.focus();
    act(() => storeOf().openChat('b'));
    await act(async () => new Promise((r) => setTimeout(r, 30)));
    expect(document.activeElement).toBe(inside);
  });
});

describe('the box takes the focus after the last gaps', () => {
  async function openA() {
    render(<App api={fakeApi({ list: two(), workspace: '/w' })} />);
    await screen.findByText('Alpha');
    fireEvent.click(row('Alpha'), { detail: 1 });
    await waitFor(() => expect(storeOf().getState().open).toEqual({ kind: 'chat', id: 'a' }));
    await waitFor(() => expect(document.activeElement).toBe(box()));
  }

  it('after Cancel and after Delete in the delete dialog', async () => {
    await openA();
    for (const name of ['Cancel', 'Delete']) {
      const menu = screen.getByLabelText('Chat menu');
      fireEvent.pointerDown(menu);
      fireEvent.click(menu);
      fireEvent.click(await screen.findByRole('menuitem', { name: /Delete/ }));
      const b = await screen.findByRole('button', { name });
      b.focus();
      fireEvent.click(b);
      await waitFor(() => expect(document.activeElement).toBe(box()));
      if (name === 'Delete') break;
    }
  });

  it('after ⌘N from the search field', async () => {
    await openA();
    const search = screen.getByRole('searchbox');
    search.focus();
    fireEvent.keyDown(search, { key: 'n', ctrlKey: true });
    await waitFor(() => expect(storeOf().getState().open.kind).toBe('fresh'));
    await waitFor(() => expect(document.activeElement).toBe(box()));
  });

  it('after New chat pressed by key', async () => {
    await openA();
    const add = screen.getByRole('button', { name: 'New chat' });
    add.focus();
    fireEvent.keyDown(add, { key: 'Enter' });
    fireEvent.click(add, { detail: 0 });
    await waitFor(() => expect(document.activeElement).toBe(box()));
  });
});
