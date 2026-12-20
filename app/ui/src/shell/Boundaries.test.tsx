// @vitest-environment jsdom
// An error in one part of the window leaves the rest working, and the root has a way out.
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import '../composer/popoverShim';
import { App, RootBoundary } from '../App';
import { fakeApi, info } from './testing';

const broken = vi.hoisted(() => ({ composer: false, sidebar: false }));
vi.mock('../composer/Composer', async (orig) => {
  const mod = await orig<typeof import('../composer/Composer')>();
  return { ...mod, Composer: () => (broken.composer ? (() => { throw new Error('box exploded'); })() : <mod.Composer />) };
});
vi.mock('../sidebar/Sidebar', async (orig) => {
  const mod = await orig<typeof import('../sidebar/Sidebar')>();
  return { ...mod, Sidebar: (p: Parameters<typeof mod.Sidebar>[0]) => (broken.sidebar ? (() => { throw new Error('list exploded'); })() : <mod.Sidebar {...p} />) };
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  broken.composer = broken.sidebar = false;
});
beforeEach(() => {
  localStorage.clear();
  document.documentElement.dataset.platform = 'other';
  window.history.replaceState({}, '', '/?dump=1');
  vi.spyOn(console, 'error').mockImplementation(() => {});
});

describe('boundaries', () => {
  it('a box that cannot be drawn leaves the sidebar and the header', async () => {
    broken.composer = true;
    render(<App api={fakeApi({ list: [info('a', { title: 'Alpha' })] })} />);
    expect(await screen.findByText('Alpha')).toBeTruthy();
    expect(screen.getByText(/The input box couldn't be drawn/)).toBeTruthy();
    expect(screen.getByRole('button', { name: 'New chat' })).toBeTruthy();
  });

  it('a sidebar that cannot be drawn leaves the chat and the box', async () => {
    broken.sidebar = true;
    render(<App api={fakeApi({ list: [info('a', { title: 'Alpha' })] })} />);
    expect(await screen.findByText(/The chat list couldn't be drawn/)).toBeTruthy();
    expect(screen.getByRole('textbox', { name: 'Message Labmate' })).toBeTruthy();
  });

  it('the root says so and offers Reload', () => {
    function Boom(): never {
      throw new Error('everything exploded');
    }
    const reload = vi.fn();
    vi.stubGlobal('location', { ...window.location, reload });
    render(
      <RootBoundary>
        <Boom />
      </RootBoundary>,
    );
    expect(screen.getByText('everything exploded')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Reload' }));
    expect(reload).toHaveBeenCalled();
    vi.unstubAllGlobals();
  });
});
