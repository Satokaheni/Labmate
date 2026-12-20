// @vitest-environment jsdom
// ⌘N changes the chat, and what was open for the chat that was left closes with it.
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import '../composer/popoverShim';
import { App } from '../App';
import { fakeApi, info } from './testing';
import type { Store } from '../state/model';

afterEach(cleanup);
beforeEach(() => {
  localStorage.clear();
  document.documentElement.dataset.platform = 'other';
  window.history.replaceState({}, '', '/?dump=1');
});
const storeOf = () => (window as unknown as { labmateStore: Store }).labmateStore;
const frame = () => act(async () => { await new Promise((r) => setTimeout(r, 40)); });

async function openAlpha() {
  const api = fakeApi({ list: [info('a', { title: 'Alpha', workspace: '/w' })] }, { searchFiles: vi.fn(async () => ['readme.md']) });
  render(<App api={api} />);
  fireEvent.click(await screen.findByText('Alpha'));
  await waitFor(() => expect(storeOf().getState().open).toEqual({ kind: 'chat', id: 'a' }));
}

describe('a new chat by the shortcut', () => {
  it('closes the + menu of the chat that was left', async () => {
    await openAlpha();
    fireEvent.click(screen.getByRole('button', { name: 'Add to message' }));
    expect(screen.queryAllByRole('menuitem').length).toBeGreaterThan(0);
    fireEvent.keyDown(window, { key: 'n', ctrlKey: true });
    await frame();
    expect(screen.queryAllByRole('menuitem')).toHaveLength(0);
  });

  it('closes the file picker of the chat that was left', async () => {
    await openAlpha();
    const box = screen.getByRole('textbox', { name: 'Message Labmate' }) as HTMLTextAreaElement;
    box.value = '@re';
    box.setSelectionRange(3, 3);
    fireEvent.input(box);
    await waitFor(() => expect(screen.getAllByRole('option').length).toBeGreaterThan(0));
    fireEvent.keyDown(window, { key: 'n', ctrlKey: true });
    await frame();
    expect(screen.queryAllByRole('option')).toHaveLength(0);
  });
});
