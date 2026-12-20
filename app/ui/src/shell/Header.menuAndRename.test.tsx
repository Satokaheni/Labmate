// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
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
const two = () => [info('a', { title: 'Alpha', workspace: '/w' }), info('b', { title: 'Beta', workspace: '/w' })];

async function openAlpha(over = {}) {
  const api = fakeApi({ list: two() }, over);
  render(<App api={api} />);
  fireEvent.click(await screen.findByText('Alpha'));
  await waitFor(() => expect(storeOf().getState().open).toEqual({ kind: 'chat', id: 'a' }));
  return api;
}

describe('a rename belongs to the chat it was typed for', () => {
  it('opening another chat saves the name to the first chat, never to the one opened', async () => {
    const api = await openAlpha();
    fireEvent.click(screen.getByRole('button', { name: 'Chat menu' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Rename' }));
    fireEvent.change(screen.getByRole('textbox', { name: 'Chat title' }), { target: { value: 'Alpha renamed' } });
    fireEvent.click(screen.getByText('Beta'));
    await waitFor(() => expect(api.renameConversation).toHaveBeenCalledWith('a', 'Alpha renamed'));
    expect(api.renameConversation).not.toHaveBeenCalledWith('b', expect.anything());
    expect(screen.queryByRole('textbox', { name: 'Chat title' })).toBeNull();
  });
});

describe('a header error belongs to its chat', () => {
  it('a refused Show in Finder is shown under the header, with a close button, and only on its own chat', async () => {
    const api = await openAlpha({ revealFolder: vi.fn(async () => Promise.reject(new Error('Finder could not open that folder.'))) });
    fireEvent.click(screen.getByRole('button', { name: 'Chat menu' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Show in Finder' }));
    const alert = await screen.findByText('Finder could not open that folder.');
    expect(alert.closest('header')).toBeNull();
    expect(screen.getByRole('button', { name: 'Close' })).toBeTruthy();
    fireEvent.click(screen.getByText('Beta'));
    await waitFor(() => expect(storeOf().getState().open).toEqual({ kind: 'chat', id: 'b' }));
    expect(screen.queryByText('Finder could not open that folder.')).toBeNull();
    expect(api.revealFolder).toHaveBeenCalledWith('/w');
  });

  it('the close button hides the error', async () => {
    await openAlpha({ revealFolder: async () => Promise.reject(new Error('Finder could not open that folder.')) });
    fireEvent.click(screen.getByRole('button', { name: 'Chat menu' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Show in Finder' }));
    await screen.findByText('Finder could not open that folder.');
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    expect(screen.queryByText('Finder could not open that folder.')).toBeNull();
  });
});

describe('the menu', () => {
  it('a fresh chat has no menu, even when it has a folder', async () => {
    const api = fakeApi({ list: two(), workspace: '/work' });
    render(<App api={api} />);
    await screen.findByRole('navigation', { name: 'Location' });
    expect(screen.queryByRole('button', { name: 'Chat menu' })).toBeNull();
  });

  it('opening it puts focus on its first item, and Escape closes it and returns focus to its button', async () => {
    await openAlpha();
    const trigger = screen.getByRole('button', { name: 'Chat menu' });
    fireEvent.click(trigger);
    const first = screen.getByRole('menuitem', { name: 'Rename' });
    expect(document.activeElement).toBe(first);
    fireEvent.keyDown(first, { key: 'Escape' });
    expect(screen.queryByRole('menu')).toBeNull();
    expect(document.activeElement).toBe(trigger);
  });

  it('arrow keys move between its items', async () => {
    await openAlpha();
    fireEvent.click(screen.getByRole('button', { name: 'Chat menu' }));
    const rename = screen.getByRole('menuitem', { name: 'Rename' });
    fireEvent.keyDown(rename, { key: 'ArrowDown' });
    expect(document.activeElement).toBe(screen.getByRole('menuitem', { name: 'Delete' }));
  });
});

describe('the delete dialog', () => {
  it('a refused delete shows its sentence in the dialog, and the dialog stays open', async () => {
    await openAlpha({ deleteConversation: async () => Promise.reject(new Error('The chat is still running.')) });
    fireEvent.click(screen.getByRole('button', { name: 'Chat menu' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Delete' }));
    const dialog = document.querySelector('dialog.delete-dialog') as HTMLDialogElement;
    expect(dialog.open).toBe(true);
    fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
    expect(await screen.findByText('The chat is still running.')).toBeTruthy();
    expect(dialog.open).toBe(true);
  });

  it('a new chat cannot be started with the shortcut while the dialog is open', async () => {
    await openAlpha();
    fireEvent.click(screen.getByRole('button', { name: 'Chat menu' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Delete' }));
    fireEvent.keyDown(window, { key: 'n', ctrlKey: true });
    expect(storeOf().getState().open).toEqual({ kind: 'chat', id: 'a' });
  });
});

describe('a rename, input and refusal', () => {
  it('Enter while an input method is composing does not save', async () => {
    const api = await openAlpha();
    fireEvent.click(screen.getByRole('button', { name: 'Chat menu' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Rename' }));
    const field = screen.getByRole('textbox', { name: 'Chat title' });
    fireEvent.change(field, { target: { value: 'Kanji' } });
    fireEvent.keyDown(field, { key: 'Enter', isComposing: true });
    expect(api.renameConversation).not.toHaveBeenCalled();
    expect(screen.getByRole('textbox', { name: 'Chat title' })).toBeTruthy();
  });

  it('a refused name stays in the field to fix, and leaving the field does not send it again', async () => {
    const api = await openAlpha({ renameConversation: vi.fn(async () => Promise.reject(new Error('That name is taken.'))) });
    fireEvent.click(screen.getByRole('button', { name: 'Chat menu' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Rename' }));
    const field = screen.getByRole('textbox', { name: 'Chat title' });
    fireEvent.change(field, { target: { value: 'Taken' } });
    fireEvent.keyDown(field, { key: 'Enter' });
    expect(await screen.findByText('That name is taken.')).toBeTruthy();
    expect((screen.getByRole('textbox', { name: 'Chat title' }) as HTMLInputElement).value).toBe('Taken');
    fireEvent.blur(screen.getByRole('textbox', { name: 'Chat title' }));
    expect(api.renameConversation).toHaveBeenCalledTimes(1);
  });
});

describe('a rename refused while leaving', () => {
  it('does not reopen the field on the old title; the refused name comes back with the field', async () => {
    const api = await openAlpha({ renameConversation: vi.fn(async () => Promise.reject(new Error('That name is taken.'))) });
    fireEvent.click(screen.getByRole('button', { name: 'Chat menu' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Rename' }));
    fireEvent.change(screen.getByRole('textbox', { name: 'Chat title' }), { target: { value: 'Taken' } });
    // ⌘N (Ctrl+N here) while the field is open.
    fireEvent.keyDown(window, { key: 'n', ctrlKey: true });
    await waitFor(() => expect(storeOf().getState().open.kind).toBe('fresh'));
    await waitFor(() => expect(api.renameConversation).toHaveBeenCalledWith('a', 'Taken'));
    storeOf().openChat('a');
    expect(await screen.findByText('That name is taken.')).toBeTruthy();
    expect(screen.queryByRole('textbox', { name: 'Chat title' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Chat menu' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Rename' }));
    expect((screen.getByRole('textbox', { name: 'Chat title' }) as HTMLInputElement).value).toBe('Taken');
  });
});

describe('the menu placement', () => {
  it('the chat menu opens below its button, not above it off the top of the window', async () => {
    await openAlpha();
    fireEvent.click(screen.getByRole('button', { name: 'Chat menu' }));
    const menu = screen.getByRole('menu', { name: 'Chat menu' }) as HTMLElement;
    expect(menu.style.top).not.toBe('');
    expect(menu.style.bottom).toBe('');
  });
});
