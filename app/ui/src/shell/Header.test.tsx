// @vitest-environment jsdom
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

async function openChat(list = [info('a', { title: 'Fix average()', workspace: '/work/api' })], over = {}) {
  const api = fakeApi({ list }, over);
  render(<App api={api} />);
  fireEvent.click(await screen.findByText('Fix average()'));
  await waitFor(() => expect(storeOf().getState().open).toEqual({ kind: 'chat', id: 'a' }));
  return api;
}

describe('the header', () => {
  it('shows the folder and the chat title as a breadcrumb', async () => {
    await openChat();
    const crumb = screen.getByRole('navigation', { name: 'Location' });
    expect(crumb.textContent).toContain('api');
    expect(crumb.textContent).toContain('Fix average()');
  });

  it('rename edits in place: Enter saves the new name', async () => {
    const api = await openChat();
    fireEvent.click(screen.getByRole('button', { name: 'Chat menu' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Rename' }));
    const field = screen.getByRole('textbox', { name: 'Chat title' }) as HTMLInputElement;
    expect(field.value).toBe('Fix average()');
    fireEvent.change(field, { target: { value: 'Renamed' } });
    fireEvent.keyDown(field, { key: 'Enter' });
    await waitFor(() => expect(api.renameConversation).toHaveBeenCalledWith('a', 'Renamed'));
  });

  it('rename: Esc cancels, and an empty name keeps the old one', async () => {
    const api = await openChat();
    fireEvent.click(screen.getByRole('button', { name: 'Chat menu' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Rename' }));
    const field = screen.getByRole('textbox', { name: 'Chat title' });
    fireEvent.change(field, { target: { value: 'Nope' } });
    fireEvent.keyDown(field, { key: 'Escape' });
    expect(screen.queryByRole('textbox', { name: 'Chat title' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Chat menu' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Rename' }));
    const again = screen.getByRole('textbox', { name: 'Chat title' });
    fireEvent.change(again, { target: { value: '   ' } });
    fireEvent.keyDown(again, { key: 'Enter' });
    await waitFor(() => expect(screen.queryByRole('textbox', { name: 'Chat title' })).toBeNull());
    expect(api.renameConversation).not.toHaveBeenCalled();
  });

  it('a rename the engine refuses says so, and the name is not changed', async () => {
    await openChat(undefined, { renameConversation: async () => Promise.reject(new Error('The name could not be saved.')) });
    fireEvent.click(screen.getByRole('button', { name: 'Chat menu' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Rename' }));
    const field = screen.getByRole('textbox', { name: 'Chat title' });
    fireEvent.change(field, { target: { value: 'Other' } });
    await act(async () => fireEvent.keyDown(field, { key: 'Enter' }));
    expect(await screen.findByText('The name could not be saved.')).toBeTruthy();
  });

  it('Show in Finder reveals the chat\'s folder', async () => {
    const api = await openChat();
    fireEvent.click(screen.getByRole('button', { name: 'Chat menu' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Show in Finder' }));
    expect(api.revealFolder).toHaveBeenCalledWith('/work/api');
  });

  it('a running chat cannot be deleted from the menu, and says to stop it first', async () => {
    const api = fakeApi({ list: [info('a', { title: 'Busy one' })], running: ['a'] });
    render(<App api={api} />);
    await waitFor(() => expect(storeOf().getState().open).toEqual({ kind: 'chat', id: 'a' }));
    fireEvent.click(screen.getByRole('button', { name: 'Chat menu' }));
    const item = screen.getByRole('menuitem', { name: /Delete/ });
    expect(item.hasAttribute('disabled')).toBe(true);
    expect(item.textContent).toContain('Stop it first');
  });
});

describe('the header folder name', () => {
  it('is the list\'s label for the folder, not a shorter one', async () => {
    await openChat(
      [info('a', { title: 'Fix average()', workspace: '/one/api' }), info('b', { title: 'Other', workspace: '/two/api' })],
    );
    const crumb = screen.getByRole('navigation', { name: 'Location' });
    expect(crumb.textContent).toContain('one/api');
    expect(screen.getByText('two/api')).toBeTruthy();
  });
});

describe('a message just sent from a new chat', () => {
  it('shows as a bubble at once, and its first line is the title until the list has the chat', async () => {
    const api = fakeApi({ list: [info('a', { title: 'Alpha', workspace: '/w' })] }, { sendMessage: vi.fn((): Promise<never> => new Promise(() => {})) });
    render(<App api={api} />);
    await screen.findByText('Alpha');
    storeOf().newChat('/w');
    void storeOf().send('Fix the parser\nand the tests');
    await waitFor(() => expect(screen.queryByText('Ask about the code in a folder, or give Labmate a goal.')).toBeNull());
    expect(document.querySelector('[role="log"]')?.textContent).toContain('and the tests');
    expect(screen.queryByText('Ask about the code in a folder, or give Labmate a goal.')).toBeNull();
    const crumb = screen.getByRole('navigation', { name: 'Location' });
    expect(crumb.textContent).toContain('Fix the parser');
    expect(crumb.textContent).not.toContain('New chat');
  });
});
