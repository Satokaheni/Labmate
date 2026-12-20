// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App, StartNotice } from '../App';
import { bootOf, fakeApi, info } from './testing';
import { ApiProvider } from '../api/context';
import { StoreProvider } from '../state/context';

afterEach(cleanup);
beforeEach(() => {
  localStorage.clear();
  document.documentElement.dataset.platform = 'other';
});

const missing = { state: 'missing' as const, path: '/Users/z/Library/Application Support/Labmate/harness/config', from_env: false };

describe('the setup screen', () => {
  it('a missing config says where it looked, and offers to choose a folder', async () => {
    render(<App api={fakeApi({ config: missing })} />);
    expect(await screen.findByText(missing.path)).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Choose config folder' })).toBeTruthy();
    expect(screen.queryByRole('searchbox')).toBeNull();
  });

  it('choosing a folder saves it and, when it is valid, leads to an empty chat', async () => {
    const api = fakeApi({ config: missing }, {
      chooseFolder: async () => '/picked/config',
      saveSettings: vi.fn(async (settings) => ({ ...bootOf({}), settings })),
    });
    render(<App api={api} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Choose config folder' }));
    await waitFor(() => expect(api.saveSettings).toHaveBeenCalledWith(expect.objectContaining({ config_dir: '/picked/config' })));
    expect(await screen.findByText(/Ask about the code/)).toBeTruthy();
  });

  it('a cancelled choice changes nothing', async () => {
    const api = fakeApi({ config: missing });
    render(<App api={api} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Choose config folder' }));
    await waitFor(() => expect(api.chooseFolder).toHaveBeenCalled());
    expect(api.saveSettings).not.toHaveBeenCalled();
  });

  it('an invalid config shows the loader\'s message and Try again', async () => {
    const api = fakeApi({ config: { state: 'invalid', path: '/cfg', message: 'models.json has no default model.', from_env: false } });
    render(<App api={api} />);
    expect(await screen.findByText('models.json has no default model.')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    await waitFor(() => expect(api.saveSettings).toHaveBeenCalled());
  });

  it('a start that failed shows the sentence and Try again, and trying again starts the store', async () => {
    let boots = 0;
    const api = fakeApi({ list: [info('a')] }, { bootstrap: async () => (boots++ === 0 ? Promise.reject(new Error('The engine is not answering.')) : fakeApi({ list: [info('a')] }).bootstrap()) });
    render(<App api={api} />);
    expect(await screen.findByText('Labmate could not start: The engine is not answering.')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    await waitFor(() => expect(screen.queryByText(/could not start/)).toBeNull());
  });

  it('StartNotice shows nothing when the store started', () => {
    const api = fakeApi({});
    const { container } = render(
      <ApiProvider api={api}>
        <StoreProvider>
          <StartNotice />
        </StoreProvider>
      </ApiProvider>,
    );
    expect(container.textContent).toBe('');
  });
});
