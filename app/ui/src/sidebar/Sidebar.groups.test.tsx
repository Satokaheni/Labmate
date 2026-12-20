// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import '../composer/popoverShim';
import { App } from '../App';
import { fakeApi, info } from '../shell/testing';
import type { Store } from '../state/model';

afterEach(cleanup);
beforeEach(() => {
  localStorage.clear();
  document.documentElement.dataset.platform = 'other';
  window.history.replaceState({}, '', '/?dump=1');
});

const storeOf = () => (window as unknown as { labmateStore: Store }).labmateStore;
/** Seven chats in one folder, the newest first: c1 is the newest, c7 the oldest. */
const seven = () => Array.from({ length: 7 }, (_, i) => info(`c${i + 1}`, { title: `Chat ${i + 1}`, workspace: '/w', updated_at: 1000 - i }));

describe('the open chat is always in its group', () => {
  it('an open chat beyond the first five is shown, not hidden behind Show more', async () => {
    render(<App api={fakeApi({ list: seven() })} />);
    await screen.findByText('Chat 1');
    storeOf().openChat('c7');
    await waitFor(() => expect(storeOf().getState().open).toEqual({ kind: 'chat', id: 'c7' }));
    await waitFor(() => expect(document.querySelector('.sidebar-list [aria-current="page"]')?.textContent).toBe('Chat 7'));
    expect(screen.getByRole('button', { name: 'Show 1 more' })).toBeTruthy();
  });
});

describe('a folded group says what is inside it', () => {
  it('shows a dot on its head when a hidden chat is running', async () => {
    render(<App api={fakeApi({ list: seven(), running: ['c6'] })} />);
    await screen.findByText('Chat 1');
    fireEvent.click(document.querySelector('.group-head') as HTMLElement);
    const head = document.querySelector('.group-head') as HTMLElement;
    await waitFor(() => expect(head.querySelector('[aria-label="Running"]')).not.toBeNull());
  });
});

describe('while searching', () => {
  it('a group head does not fold, since every match is shown', async () => {
    render(<App api={fakeApi({ list: seven() })} />);
    await screen.findByText('Chat 1');
    fireEvent.change(screen.getByRole('searchbox', { name: 'Search chats' }), { target: { value: 'Chat' } });
    const head = document.querySelector('.group-head') as HTMLButtonElement;
    expect(head.disabled).toBe(true);
  });
});

describe('a chat whose folder is gone', () => {
  it('⌘N from it starts a new chat in the default folder', async () => {
    render(<App api={fakeApi({ list: [info('gone', { title: 'Gone', workspace: '/gone', workspace_exists: false })], workspace: '/default' })} />);
    await screen.findByText('Gone');
    storeOf().openChat('gone');
    await waitFor(() => expect(storeOf().getState().open).toEqual({ kind: 'chat', id: 'gone' }));
    fireEvent.keyDown(window, { key: 'n', ctrlKey: true });
    await waitFor(() => expect(storeOf().getState().open.kind).toBe('fresh'));
    const open = storeOf().getState().open;
    expect(open.kind === 'fresh' && storeOf().getState().fresh[open.token].workspace).toBe('/default');
  });
});

describe('the search field', () => {
  it('Esc clears a search and leaves the drawer open (m2: one Esc, one action)', async () => {
    vi.stubGlobal('matchMedia', (query: string) => ({ matches: query.includes('767.98'), media: query, addEventListener: () => {}, removeEventListener: () => {} }));
    try {
      render(<App api={fakeApi({ list: seven() })} />);
      fireEvent.click(await screen.findByRole('button', { name: 'Show chats' }));
      const field = screen.getByRole('searchbox', { name: 'Search chats' });
      fireEvent.change(field, { target: { value: 'Chat' } });
      fireEvent.keyDown(field, { key: 'Escape' });
      expect((field as HTMLInputElement).value).toBe('');
      expect(document.querySelector('.frame')?.getAttribute('data-drawer')).toBe('open');
    } finally {
      vi.unstubAllGlobals();
    }
  });
});

describe('a theme that is not saved', () => {
  it('says so in the sidebar', async () => {
    render(<App api={fakeApi({ list: [] }, { saveSettings: vi.fn(async () => Promise.reject(new Error('The theme could not be saved.'))) })} />);
    fireEvent.click(await screen.findByRole('radio', { name: 'Dark' }));
    expect(await screen.findByText('The theme could not be saved.')).toBeTruthy();
  });
});

describe('a fresh chat that failed', () => {
  it('its heading says it could not be sent', async () => {
    render(<App api={fakeApi({ list: [info('a', { title: 'Alpha' })] }, { sendMessage: vi.fn(async () => Promise.reject(new Error('The engine refused it.'))) })} />);
    await screen.findByRole('complementary', { name: 'Sidebar' });
    storeOf().newChat('/w');
    await storeOf().send('hello');
    // A kept chat is listed while another one is open.
    storeOf().openChat('a');
    expect(await screen.findByRole('heading', { name: "Couldn't be sent" })).toBeTruthy();
  });

  it('a draft that was never sent and a failed one are two groups, each shown only when it has something', async () => {
    render(<App api={fakeApi({ list: [info('a', { title: 'Alpha' })] }, { sendMessage: vi.fn(async () => Promise.reject(new Error('The engine refused it.'))) })} />);
    await screen.findByRole('complementary', { name: 'Sidebar' });
    storeOf().newChat('/w');
    await storeOf().send('failed one');
    storeOf().newChat('/w');
    storeOf().setDraft?.('just typed');
    storeOf().openChat('a');
    expect(await screen.findByRole('heading', { name: "Couldn't be sent" })).toBeTruthy();
    expect(screen.queryByRole('heading', { name: 'Not sent' })).toBeTruthy();
    const failedGroup = screen.getByRole('heading', { name: "Couldn't be sent" }).closest('section')!;
    expect(failedGroup.textContent).toContain('failed one');
    expect(failedGroup.textContent).not.toContain('just typed');
    // The mark is on the row that failed, not on the other one.
    expect(failedGroup.querySelector('[aria-label="Has an error you have not seen"], .error-dot')).not.toBeNull();
    const draftGroup = screen.getByRole('heading', { name: 'Not sent' }).closest('section')!;
    expect(draftGroup.querySelector('.error-dot')).toBeNull();
  });
});
