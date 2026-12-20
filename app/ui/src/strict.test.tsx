// @vitest-environment jsdom
import { StrictMode } from 'react';
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, expect, it } from 'vitest';
import './composer/popoverShim';
import { App } from './App';
import { fakeApi, info } from './shell/testing';
afterEach(cleanup);
for (const strict of [false, true]) it(`rename opens its field, StrictMode ${strict}`, async () => {
  const app = <App api={fakeApi({ list: [info('a', { title: 'Alpha' })] })} />;
  render(strict ? <StrictMode>{app}</StrictMode> : app);
  fireEvent.click(await screen.findByText('Alpha'));
  fireEvent.click(await screen.findByRole('button', { name: 'Chat menu' }));
  await act(async () => fireEvent.click(screen.getByRole('menuitem', { name: 'Rename' })));
  expect(screen.queryByRole('textbox', { name: 'Chat title' })).not.toBeNull();
});
