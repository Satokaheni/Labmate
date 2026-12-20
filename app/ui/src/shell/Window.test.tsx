// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '../App';
import { bootOf, fakeApi, info } from './testing';
import type { Store } from '../state/model';

afterEach(cleanup);
beforeEach(() => {
  localStorage.clear();
  document.documentElement.dataset.platform = 'other';
  window.history.replaceState({}, '', '/?dump=1');
});

const storeOf = () => (window as unknown as { labmateStore: Store }).labmateStore;
const invalid = { state: 'invalid' as const, path: '/cfg', message: 'models.toml has a mistake at line 4.', from_env: false };

describe('a window once set up stays up', () => {
  it('when the config becomes unusable, the window stays and the box says so, with Try again', async () => {
    let reads = 0;
    const api = fakeApi({ list: [info('a', { title: 'Alpha' })] }, {
      bootstrap: vi.fn(async () => (reads++ === 0 ? bootOf({ list: [info('a', { title: 'Alpha' })] }) : bootOf({ config: invalid }))),
    });
    render(<App api={api} />);
    await screen.findByText('Alpha');
    await storeOf().reloadConfig();
    expect(await screen.findByText(/^models.toml has a mistake at line 4\. The file is in /)).toBeTruthy();
    expect(screen.getByRole('complementary', { name: 'Sidebar' })).toBeTruthy();
    expect(screen.queryByRole('heading', { name: "Couldn't read its config" })).toBeNull();
    expect(screen.queryByRole('heading', { name: "Labmate couldn't read its config" })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    await waitFor(() => expect(api.bootstrap).toHaveBeenCalledTimes(3));
  });
});

describe('a window that has not started', () => {
  it('is blank until the engine answers: no chats-yet line and no folder prompt', async () => {
    render(<App api={fakeApi({}, { bootstrap: vi.fn(() => new Promise<never>(() => {})) })} />);
    await new Promise((r) => setTimeout(r, 50));
    expect(screen.queryByText('No chats yet.')).toBeNull();
    expect(screen.queryByText('Choose a folder to work in')).toBeNull();
    expect(screen.queryByRole('complementary', { name: 'Sidebar' })).toBeNull();
  });
});

describe('a blocked chat', () => {
  it('offers a new chat in its folder, when the engine gave the reason', async () => {
    const api = fakeApi({ list: [info('a', { title: 'Alpha', workspace: '/work/api' })] }, {
      openConversation: vi.fn(async () => ({ info: info('a', { title: 'Alpha', workspace: '/work/api' }), events: [], blocked_reason: 'The model is not set up.', unsaved: [] })),
    });
    render(<App api={api} />);
    fireEvent.click(await screen.findByText('Alpha'));
    expect(await screen.findByText('The model is not set up.')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'New chat in this folder' }));
    await waitFor(() => expect(storeOf().getState().open.kind).toBe('fresh'));
    const open = storeOf().getState().open;
    expect(open.kind === 'fresh' && storeOf().getState().fresh[open.token].workspace).toBe('/work/api');
  });
});
