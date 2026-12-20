// @vitest-environment jsdom
// Fix round 2: Esc that closes a field, a drawer or a dialog does not count toward a stop; the header is
// one row with the error under it; a missing folder keeps its name in the header; and the window works
// under StrictMode (which mounts, unmounts and mounts again in development).
import { StrictMode } from 'react';
import { readFileSync } from 'node:fs';
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import '../composer/popoverShim';
import { App } from '../App';
import { fakeApi, info } from './testing';
import type { Store } from '../state/model';

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});
beforeEach(() => {
  localStorage.clear();
  document.documentElement.dataset.platform = 'other';
  window.history.replaceState({}, '', '/?dump=1');
});

const storeOf = () => (window as unknown as { labmateStore: Store }).labmateStore;
const frame = () => act(async () => { await new Promise((r) => setTimeout(r, 40)); });

function narrowWindow() {
  vi.stubGlobal('matchMedia', (query: string) => ({
    matches: query.includes('767.98'),
    media: query,
    addEventListener: () => {},
    removeEventListener: () => {},
  }));
}

/** Alpha is running (its run is live), so Esc in the open chat would stop it on a second press. */
function runningAlpha(over = {}) {
  return fakeApi({ list: [info('a', { title: 'Alpha', workspace: '/w' })], running: ['a'] }, over);
}

async function openAlpha(api: ReturnType<typeof fakeApi>, strict = false) {
  const app = <App api={api} />;
  render(strict ? <StrictMode>{app}</StrictMode> : app);
  fireEvent.click((await screen.findAllByText('Alpha'))[0]);
  await waitFor(() => expect(storeOf().getState().open).toEqual({ kind: 'chat', id: 'a' }));
}

describe('I9: an Esc that closes a field, a drawer or a dialog does not stop a live run', () => {
  it('Esc closing the rename field does not count: the next Esc alone does not stop the run', async () => {
    const api = runningAlpha();
    await openAlpha(api);
    fireEvent.click(screen.getByRole('button', { name: 'Chat menu' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Rename' }));
    fireEvent.keyDown(screen.getByRole('textbox', { name: 'Chat title' }), { key: 'Escape' });
    fireEvent.keyDown(document.body, { key: 'Escape' });
    await frame();
    expect(api.stopRun).toHaveBeenCalledTimes(0);
  });

  it('control: two Esc with nothing open stop the live run', async () => {
    const api = runningAlpha();
    await openAlpha(api);
    fireEvent.keyDown(document.body, { key: 'Escape' });
    fireEvent.keyDown(document.body, { key: 'Escape' });
    await frame();
    expect(api.stopRun).toHaveBeenCalledTimes(1);
  });

  it('Esc closing the drawer, pressed twice, does not stop the run', async () => {
    narrowWindow();
    const api = runningAlpha();
    await openAlpha(api);
    fireEvent.click(screen.getByRole('button', { name: 'Show chats' }));
    expect(document.querySelector('.frame')?.getAttribute('data-drawer')).toBe('open');
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(document.querySelector('.frame')?.getAttribute('data-drawer')).toBe('closed');
    fireEvent.keyDown(document.body, { key: 'Escape' });
    await frame();
    expect(api.stopRun).toHaveBeenCalledTimes(0);
  });

  it('Esc in the open delete dialog does not stop the run', async () => {
    const api = fakeApi({ list: [info('a', { title: 'Alpha', workspace: '/w' })] });
    await openAlpha(api);
    // The dialog is open first (Delete is off while a run is going); the run starts under it.
    fireEvent.click(screen.getByRole('button', { name: 'Chat menu' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Delete' }));
    expect(document.querySelector('dialog[open]')).not.toBeNull();
    await act(async () => {
      void storeOf().send('go on');
    });
    await waitFor(() => expect(storeOf().getState().chats.a.running).toBe(true));
    fireEvent.keyDown(window, { key: 'Escape' });
    fireEvent.keyDown(window, { key: 'Escape' });
    await frame();
    expect(api.stopRun).toHaveBeenCalledTimes(0);
  });
});

describe('N2: the window works under StrictMode', () => {
  it('rename opens and Esc closes it, under StrictMode', async () => {
    const api = fakeApi({ list: [info('a', { title: 'Alpha' })] });
    await openAlpha(api, true);
    fireEvent.click(screen.getByRole('button', { name: 'Chat menu' }));
    await act(async () => fireEvent.click(screen.getByRole('menuitem', { name: 'Rename' })));
    expect(screen.queryByRole('textbox', { name: 'Chat title' })).not.toBeNull();
    fireEvent.keyDown(screen.getByRole('textbox', { name: 'Chat title' }), { key: 'Escape' });
    await frame();
    expect(screen.queryByRole('textbox', { name: 'Chat title' })).toBeNull();
  });

  it('the drawer opens and Esc closes it, under StrictMode', async () => {
    narrowWindow();
    const api = fakeApi({ list: [info('a', { title: 'Alpha' })] });
    await openAlpha(api, true);
    fireEvent.click(screen.getByRole('button', { name: 'Show chats' }));
    expect(document.querySelector('.frame')?.getAttribute('data-drawer')).toBe('open');
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(document.querySelector('.frame')?.getAttribute('data-drawer')).toBe('closed');
  });

  it('the delete dialog opens and Cancel closes it, under StrictMode', async () => {
    const api = fakeApi({ list: [info('a', { title: 'Alpha' })] });
    await openAlpha(api, true);
    fireEvent.click(screen.getByRole('button', { name: 'Chat menu' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Delete' }));
    expect(document.querySelector('dialog[open]')).not.toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    await frame();
    expect(document.querySelector('dialog[open]')).toBeNull();
  });

  it('the file picker opens from "@", under StrictMode', async () => {
    const api = fakeApi({ list: [info('a', { title: 'Alpha' })] }, { searchFiles: vi.fn(async () => ['readme.md']) });
    await openAlpha(api, true);
    const box = screen.getByRole('textbox', { name: 'Message Labmate' }) as HTMLTextAreaElement;
    box.value = '@re';
    box.setSelectionRange(3, 3);
    fireEvent.input(box);
    await waitFor(() => expect(screen.getAllByRole('option').length).toBeGreaterThan(0));
  });
});

describe('N1: the header is one row, and the error is its own row under it', () => {
  it('an error from Show in Finder is outside the header, right after it', async () => {
    const api = fakeApi(
      { list: [info('a', { title: 'Alpha', workspace: '/w' })] },
      { revealFolder: vi.fn(async () => Promise.reject(new Error('Finder could not open that folder.'))) },
    );
    await openAlpha(api);
    fireEvent.click(screen.getByRole('button', { name: 'Chat menu' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Show in Finder' }));
    const alert = await screen.findByText('Finder could not open that folder.');
    const row = alert.closest('[role="alert"]') as HTMLElement;
    expect(row.closest('header')).toBeNull();
    expect(row.previousElementSibling?.tagName).toBe('HEADER');
  });

  it('a long title has its full text as its tooltip', async () => {
    const long = 'A very long chat title that will not fit in one header row at 768 pixels wide';
    const api = fakeApi({ list: [info('a', { title: long, workspace: '/w' })] });
    render(<App api={api} />);
    fireEvent.click((await screen.findAllByText(long))[0]);
    await waitFor(() => expect(storeOf().getState().open).toEqual({ kind: 'chat', id: 'a' }));
    const title = document.querySelector('.crumb-title') as HTMLElement;
    expect(title.getAttribute('title')).toBe(long);
  });

  it('the header does not wrap, and the title takes the spare width with an ellipsis', () => {
    const css = ['../styles/header.css', '../styles/shell.css'].map((f) => readFileSync(new URL(f, import.meta.url), 'utf8')).join('\n');
    const header = css.match(/\.frame-header\s*\{[^}]*\}/)?.[0] ?? '';
    expect(header).not.toMatch(/flex-wrap:\s*wrap/);
    const title = css.match(/\.crumb-title\s*\{[^}]*\}/)?.[0] ?? '';
    expect(title).toMatch(/text-overflow:\s*ellipsis/);
  });
});

describe('N3: a missing folder keeps its name in the header', () => {
  const gone = () => fakeApi({ list: [info('a', { title: 'Alpha', workspace: '/gone/proj', workspace_exists: false })] });

  it('the header shows the folder of a chat whose folder is gone', async () => {
    await openAlpha(gone());
    const folder = document.querySelector('.crumb-folder') as HTMLElement | null;
    expect(folder).not.toBeNull();
    expect(folder?.getAttribute('title')).toBe('/gone/proj');
  });

  it('the banner names the missing folder with the shared sentence', async () => {
    await openAlpha(gone());
    expect(
      screen.getByText('The folder /gone/proj no longer exists, so this chat can be read but not continued.'),
    ).toBeTruthy();
  });

  it('⌘N starts a chat in the default folder, not the missing one', async () => {
    await openAlpha(gone());
    fireEvent.keyDown(document, { key: 'n', ctrlKey: true });
    await frame();
    const s = storeOf().getState();
    expect(s.open.kind).toBe('fresh');
    const workspace = s.open.kind === 'fresh' ? s.fresh[s.open.token]?.workspace : undefined;
    expect(workspace).not.toBe('/gone/proj');
  });
});
