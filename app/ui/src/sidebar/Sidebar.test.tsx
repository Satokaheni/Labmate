// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { App } from '../App';
import { fakeApi, info } from '../shell/testing';
import type { Store } from '../state/model';

afterEach(cleanup);

type Dev = { labmateStore: Store };
const storeOf = () => (window as unknown as Dev).labmateStore;

beforeEach(() => {
  localStorage.clear();
  document.documentElement.removeAttribute('data-theme');
  document.documentElement.dataset.platform = 'other';
  // The dev-only hook that exposes the store to a check.
  window.history.replaceState({}, '', '/?dump=1');
});

/** Seven chats in one folder, newest first by title number. */
const seven = () => Array.from({ length: 7 }, (_, i) => info(`chat-${i + 1}`, { updated_at: 100 + i }));

const titles = () => screen.queryAllByRole('button').filter((b) => b.dataset.row === 'chat').map((b) => b.textContent);

describe('the chat list', () => {
  it('shows five chats per folder, newest first, and Show more reveals the rest', async () => {
    render(<App api={fakeApi({ list: seven() })} />);
    await waitFor(() => expect(titles()).toHaveLength(5));
    expect(titles()[0]).toBe('chat-7');
    fireEvent.click(screen.getByRole('button', { name: 'Show 2 more' }));
    expect(titles()).toHaveLength(7);
  });

  it('two folders with the same last name show their parent too, with the full path as the title', async () => {
    const list = [info('a', { workspace: '/home/z/work/api', updated_at: 2 }), info('b', { workspace: '/home/z/old/api', updated_at: 1 })];
    render(<App api={fakeApi({ list })} />);
    const work = await screen.findByRole('button', { name: 'work/api' });
    expect(work.getAttribute('title')).toBe('/home/z/work/api');
    expect(screen.getByRole('button', { name: 'old/api' })).toBeTruthy();
  });

  it('folding a group hides its chats, and the fold is remembered', async () => {
    const { unmount } = render(<App api={fakeApi({ list: [info('a', { updated_at: 2 }), info('b', { updated_at: 1 })] })} />);
    const header = await screen.findByRole('button', { name: 'api' });
    fireEvent.click(header);
    expect(header.getAttribute('aria-expanded')).toBe('false');
    expect(screen.queryByText('a')).toBeNull();
    expect(localStorage.getItem('labmate.foldedGroups')).toContain('/work/api');
    unmount();
    render(<App api={fakeApi({ list: [info('a', { updated_at: 2 })] })} />);
    expect((await screen.findByRole('button', { name: 'api' })).getAttribute('aria-expanded')).toBe('false');
  });

  it('search shows every match by title, ignoring case, without the five-chat limit; Esc clears it', async () => {
    const list = Array.from({ length: 8 }, (_, i) => info(`c${i}`, { title: i % 2 === 0 ? `Fix bug ${i}` : `Other ${i}`, updated_at: 10 + i }));
    render(<App api={fakeApi({ list })} />);
    await waitFor(() => expect(titles()).toHaveLength(5));
    const search = screen.getByRole('searchbox', { name: 'Search chats' });
    fireEvent.change(search, { target: { value: 'FIX' } });
    expect(titles()).toHaveLength(4);
    expect(screen.queryByRole('button', { name: 'Show 0 more' })).toBeNull();
    fireEvent.keyDown(search, { key: 'Escape' });
    expect((search as HTMLInputElement).value).toBe('');
    expect(titles()).toHaveLength(5);
  });

  it('a running chat shows a spinner, and a chat with no run does not', async () => {
    render(<App api={fakeApi({ list: [info('a', { title: 'Busy' }), info('b', { title: 'Idle' })], running: ['a'] })} />);
    const side = await screen.findByRole('complementary', { name: 'Sidebar' });
    const busy = within(side).getByText('Busy');
    await waitFor(() => expect(within(busy.closest('button')!).getByRole('status', { name: 'Running' })).toBeTruthy());
    expect(within(within(side).getByText('Idle').closest('button')!).queryByRole('status')).toBeNull();
  });
});

describe('the sidebar\'s other parts', () => {
  it('Not sent lists a kept fresh chat with its first line, and clicking it opens it', async () => {
    render(<App api={fakeApi({ list: [info('a')] })} />);
    await waitFor(() => expect(storeOf()).toBeDefined());
    await act(async () => {
      storeOf().newChat('/work/api');
    });
    const token = storeOf().getState().open;
    expect(token.kind).toBe('fresh');
    await act(async () => {
      storeOf().setDraft('Compare the two runs\nsecond line');
      storeOf().newChat('/work/other');
    });
    const kept = await screen.findByRole('button', { name: 'Compare the two runs' });
    expect(kept.textContent).not.toContain('second line');
    fireEvent.click(kept);
    expect(storeOf().getState().open.kind).toBe('fresh');
    expect(storeOf().getState().fresh[(token as { token: number }).token].draft).toContain('second line');
  });

  it('a kept fresh chat can be discarded', async () => {
    render(<App api={fakeApi({ list: [info('a')] })} />);
    await waitFor(() => expect(storeOf()).toBeDefined());
    await act(async () => {
      storeOf().newChat('/work/api');
      storeOf().setDraft('Throw me away');
      storeOf().newChat('/work/other');
    });
    fireEvent.click(await screen.findByRole('button', { name: 'Discard "Throw me away"' }));
    expect(screen.queryByText('Throw me away')).toBeNull();
  });

  it('⌘N starts a new chat in the open chat\'s folder', async () => {
    document.documentElement.dataset.platform = 'macos';
    render(<App api={fakeApi({ list: [info('a', { workspace: '/work/api' })] })} />);
    fireEvent.click(await screen.findByText('a'));
    await waitFor(() => expect(storeOf().getState().open).toEqual({ kind: 'chat', id: 'a' }));
    fireEvent.keyDown(document, { key: 'n', metaKey: true });
    const open = storeOf().getState().open;
    expect(open.kind).toBe('fresh');
    expect(storeOf().getState().fresh[(open as { token: number }).token].workspace).toBe('/work/api');
  });

  it('Ctrl+N is the shortcut on other systems', async () => {
    render(<App api={fakeApi({ list: [info('a')] })} />);
    fireEvent.click(await screen.findByText('a'));
    await waitFor(() => expect(storeOf().getState().open).toEqual({ kind: 'chat', id: 'a' }));
    fireEvent.keyDown(document, { key: 'n', ctrlKey: true });
    expect(storeOf().getState().open.kind).toBe('fresh');
  });

  it('the theme radios set the saved theme and the page theme', async () => {
    const api = fakeApi({ list: [] });
    render(<App api={api} />);
    fireEvent.click(await screen.findByRole('radio', { name: 'Dark' }));
    await waitFor(() => expect(api.saveSettings).toHaveBeenCalledWith(expect.objectContaining({ theme: 'dark' })));
    expect(document.documentElement.getAttribute('data-theme')).toBe('dark');
    await waitFor(() => expect(screen.getByRole('radio', { name: 'Dark' }).getAttribute('aria-checked')).toBe('true'));
  });

  it('collapsed, the rail keeps New chat and the toggle, and the choice is remembered', async () => {
    render(<App api={fakeApi({ list: [info('a')] })} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Hide sidebar' }));
    expect(screen.queryByRole('searchbox')).toBeNull();
    expect(screen.getByRole('button', { name: 'New chat' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Show sidebar' })).toBeTruthy();
    expect(localStorage.getItem('labmate.sidebarCollapsed')).toBe('1');
  });

  it('the drag handle is a focusable separator that the arrow keys resize and remember', async () => {
    render(<App api={fakeApi({ list: [] })} />);
    const handle = await screen.findByRole('separator', { name: 'Resize sidebar' });
    expect(handle.getAttribute('aria-valuenow')).toBe('280');
    fireEvent.keyDown(handle, { key: 'ArrowRight' });
    expect(handle.getAttribute('aria-valuenow')).toBe('288');
    expect(localStorage.getItem('labmate.sidebarWidth')).toBe('288');
  });
});
