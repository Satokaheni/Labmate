// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '../App';
import { fakeApi, info } from './testing';

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

beforeEach(() => {
  localStorage.clear();
  document.documentElement.dataset.platform = 'other';
  window.history.replaceState({}, '', '/?dump=1');
});

/** Makes the window narrow (or not): a media query that matches under the drawer width. */
function narrowWindow(narrow: boolean) {
  const listeners = new Set<() => void>();
  vi.stubGlobal('matchMedia', (query: string) => ({
    matches: narrow && query.includes('767.98'),
    media: query,
    addEventListener: (_: string, cb: () => void) => listeners.add(cb),
    removeEventListener: (_: string, cb: () => void) => listeners.delete(cb),
  }));
}

describe('a narrow window', () => {
  it('turns the sidebar into a drawer that a button opens, Esc closes, and a chat chosen closes', async () => {
    narrowWindow(true);
    render(<App api={fakeApi({ list: [info('a', { title: 'Only chat' })] })} />);
    const frame = await waitFor(() => {
      const el = document.querySelector('.frame');
      expect(el?.getAttribute('data-narrow')).toBe('true');
      return el!;
    });
    expect(frame.getAttribute('data-drawer')).toBe('closed');
    expect(screen.queryByRole('button', { name: 'Hide sidebar' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Show chats' }));
    expect(frame.getAttribute('data-drawer')).toBe('open');
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(frame.getAttribute('data-drawer')).toBe('closed');
    fireEvent.click(screen.getByRole('button', { name: 'Show chats' }));
    act(() => fireEvent.click(screen.getByText('Only chat')));
    expect(frame.getAttribute('data-drawer')).toBe('closed');
  });

  it('a wide window has the sidebar beside the centre, with no drawer button', async () => {
    narrowWindow(false);
    render(<App api={fakeApi({ list: [] })} />);
    await screen.findByRole('complementary', { name: 'Sidebar' });
    expect(screen.queryByRole('button', { name: 'Show chats' })).toBeNull();
    expect(document.querySelector('.frame')?.getAttribute('data-narrow')).toBe('false');
  });
});

describe('the window\'s shell', () => {
  it('applies the saved theme to the page', async () => {
    render(<App api={fakeApi({ list: [], theme: 'dark' })} />);
    await waitFor(() => expect(document.documentElement.getAttribute('data-theme')).toBe('dark'));
  });
});
