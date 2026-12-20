// @vitest-environment jsdom
// Retry sends what is in the box, so with an empty box it is not offered.
import './popoverShim';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { App } from '../App';
import { fakeApi, info } from '../shell/testing';

afterEach(cleanup);

describe('Retry', () => {
  it('goes away when the box is emptied, and comes back with text', async () => {
    window.history.replaceState({}, '', '/?dump=1');
    const api = fakeApi({ list: [info('a', { title: 'Alpha', workspace: '/w' })] }, { sendMessage: vi.fn(async () => Promise.reject(new Error('Refused.'))) });
    render(<App api={api} />);
    fireEvent.click((await screen.findAllByText('Alpha'))[0]);
    const box = (await screen.findByRole('textbox', { name: 'Message Labmate' })) as HTMLTextAreaElement;
    box.value = 'hello';
    fireEvent.input(box);
    fireEvent.keyDown(box, { key: 'Enter' });
    expect(await screen.findByRole('button', { name: 'Retry' })).toBeTruthy();
    box.value = '';
    fireEvent.input(box);
    await waitFor(() => expect(screen.queryByRole('button', { name: 'Retry' })).toBeNull());
    box.value = 'again';
    fireEvent.input(box);
    await waitFor(() => expect(screen.getByRole('button', { name: 'Retry' })).toBeTruthy());
  });
});
