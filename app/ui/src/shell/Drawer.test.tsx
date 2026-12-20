// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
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
});

function narrowWindow() {
  vi.stubGlobal('matchMedia', (query: string) => ({
    matches: query.includes('767.98'),
    media: query,
    addEventListener: () => {},
    removeEventListener: () => {},
  }));
}

const sidebarOf = () => document.querySelector('.frame-sidebar') as HTMLElement;
const mainOf = () => document.querySelector('.frame-main') as HTMLElement;

describe('a closed drawer is out of the way', () => {
  it('the sidebar is inert while closed, and the page is not', async () => {
    narrowWindow();
    render(<App api={fakeApi({ list: [info('a', { title: 'One' })] })} />);
    await screen.findByRole('button', { name: 'Show chats' });
    expect(sidebarOf().hasAttribute('inert')).toBe(true);
    expect(mainOf().hasAttribute('inert')).toBe(false);
  });

  it('opening it moves focus into it and makes the page inert; Escape closes it and returns focus to the button', async () => {
    narrowWindow();
    render(<App api={fakeApi({ list: [info('a', { title: 'One' })] })} />);
    const button = await screen.findByRole('button', { name: 'Show chats' });
    fireEvent.click(button);
    await waitFor(() => expect(sidebarOf().hasAttribute('inert')).toBe(false));
    expect(mainOf().hasAttribute('inert')).toBe(true);
    expect(sidebarOf().contains(document.activeElement)).toBe(true);
    fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => expect(sidebarOf().hasAttribute('inert')).toBe(true));
    expect(mainOf().hasAttribute('inert')).toBe(false);
    expect(document.activeElement).toBe(button);
  });
});

describe('the resize handle', () => {
  it('a press on it starts a drag, and does not select text', async () => {
    render(<App api={fakeApi({ list: [] })} />);
    const handle = await screen.findByRole('separator', { name: 'Resize sidebar' });
    const notCancelled = fireEvent.pointerDown(handle, { clientX: 280, pointerId: 1, button: 0 });
    expect(notCancelled).toBe(false);
  });
});

describe('a new chat with the drawer open', () => {
  it('closes the drawer, so the page is usable', async () => {
    narrowWindow();
    render(<App api={fakeApi({ list: [info('a', { title: 'One' })] })} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Show chats' }));
    await waitFor(() => expect(sidebarOf().hasAttribute('inert')).toBe(false));
    fireEvent.keyDown(window, { key: 'n', ctrlKey: true });
    await waitFor(() => expect(sidebarOf().hasAttribute('inert')).toBe(true));
    expect(mainOf().hasAttribute('inert')).toBe(false);
  });
});
