// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { App } from '../App';
import { fakeApi, info } from './testing';

afterEach(cleanup);
beforeEach(() => {
  localStorage.clear();
  document.documentElement.dataset.platform = 'other';
  window.history.replaceState({}, '', '/?dump=1');
});

describe('an empty chat', () => {
  it('a new user sees the mark, one line, a folder chip and the input box in the middle', async () => {
    render(<App api={fakeApi({ list: [], workspace: '/work/api' })} />);
    expect((await screen.findAllByRole('img', { name: 'Labmate' })).length).toBeGreaterThan(0);
    expect(screen.getByText(/Ask about the code in a folder/)).toBeTruthy();
    expect(screen.getByRole('button', { name: 'api' })).toBeTruthy();
    expect(screen.getByRole('textbox', { name: 'Message Labmate' }).closest('.centre-empty')).toBeTruthy();
  });

  it('picking another folder in the chip sets the folder of the new chat', async () => {
    const api = fakeApi({ list: [], workspace: '/work/api' }, { chooseFolder: async () => '/work/other' });
    render(<App api={api} />);
    fireEvent.click(await screen.findByRole('button', { name: 'api' }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'other' })).toBeTruthy());
  });
});

describe('a first launch with a config', () => {
  it('shows the empty chat, and a chat named in the list opens', async () => {
    render(<App api={fakeApi({ list: [info('a', { title: 'Tests for factorial' })] })} />);
    expect(await screen.findByText(/Ask about the code in a folder/)).toBeTruthy();
    fireEvent.click(screen.getByText('Tests for factorial'));
    await waitFor(() => expect(screen.queryByText(/Ask about the code in a folder/)).toBeNull());
  });
});

describe('a new chat with no folder', () => {
  it('has no folder chip: the box says Choose a folder to work in, once', async () => {
    const { render, screen, cleanup } = await import('@testing-library/react');
    const { App } = await import('../App');
    const { fakeApi } = await import('./testing');
    render(<App api={fakeApi({ list: [], workspace: null })} />);
    await screen.findByText('Ask about the code in a folder, or give Labmate a goal.');
    expect(screen.queryByRole('button', { name: 'Choose a folder' })).toBeNull();
    expect(screen.getAllByRole('button', { name: 'Choose a folder to work in' })).toHaveLength(1);
    cleanup();
  });
});
