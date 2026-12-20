// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, expect, it } from 'vitest';
import { App } from '../App';
import { fakeApi } from '../composer/fakeApi';

afterEach(cleanup);
beforeEach(() => {
  localStorage.clear();
  window.history.replaceState({}, '', '/?dump=1');
});

it('the input box stays the same one, and keeps the focus, when a new chat becomes a real one', async () => {
  render(<App api={fakeApi()} />);
  const box = await screen.findByRole('textbox', { name: 'Message Labmate' });
  box.focus();
  fireEvent.input(box, { target: { value: 'fix the tests' } });
  fireEvent.keyDown(box, { key: 'Enter' });
  await waitFor(() => expect(box.closest('.centre-empty')).toBeNull());
  expect(box.isConnected).toBe(true);
  expect(document.activeElement).toBe(box);
});
