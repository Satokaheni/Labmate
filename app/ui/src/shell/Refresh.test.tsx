// @vitest-environment jsdom
import { cleanup, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, expect, it } from 'vitest';
import '../composer/popoverShim';
import { App } from '../App';
import { fakeApi, info } from './testing';

afterEach(cleanup);
beforeEach(() => {
  localStorage.clear();
  document.documentElement.dataset.platform = 'other';
  window.history.replaceState({}, '', '/?dump=1');
});

it('the list is read again when the window gets the focus, so a chat continued elsewhere shows up', async () => {
  const api = fakeApi({ list: [info('a', { title: 'Alpha' })] });
  render(<App api={api} />);
  await screen.findByText('Alpha');
  const before = (api.listConversations as unknown as { mock: { calls: unknown[] } }).mock.calls.length;
  window.dispatchEvent(new Event('focus'));
  await waitFor(() => expect((api.listConversations as unknown as { mock: { calls: unknown[] } }).mock.calls.length).toBeGreaterThan(before));
});
