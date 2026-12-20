// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App, StartNotice } from '../App';
import { ApiProvider } from '../api/context';
import { StoreProvider } from '../state/context';
import { bootOf, fakeApi, info } from './testing';

afterEach(cleanup);
beforeEach(() => {
  localStorage.clear();
  document.documentElement.dataset.platform = 'other';
});

const PATH = '/Users/z/Library/Application Support/Labmate/harness/config';
const missing = { state: 'missing' as const, path: PATH, from_env: false };
const invalid = { state: 'invalid' as const, path: PATH, message: 'harness.toml has a mistake at line 12, column 9.', from_env: false };
const HARNESS_LINE = 'In the Labmate repo that is harness/config.';

describe('the setup screen, before anything was chosen', () => {
  it('a missing config names the two files, the folder to pick, and where it looked', async () => {
    render(<App api={fakeApi({ config: missing })} />);
    expect(await screen.findByRole('heading', { name: "Choose Labmate's config folder" })).toBeTruthy();
    expect(screen.getByText(/Labmate needs the folder that holds harness\.toml and models\.toml/)).toBeTruthy();
    expect(screen.getByText(new RegExp(HARNESS_LINE))).toBeTruthy();
    expect(screen.getByText(`It looked in ${PATH}.`)).toBeTruthy();
  });

  it('a missing config offers Choose config folder as the accent button, and Try again', async () => {
    render(<App api={fakeApi({ config: missing })} />);
    expect((await screen.findByRole('button', { name: 'Choose config folder' })).className).toContain('primary-button');
    expect(screen.getByRole('button', { name: 'Try again' }).className).toContain('secondary-button');
  });
});

describe('the setup screen, after a choice', () => {
  it('a folder with no harness.toml says so, and the next step is still given', async () => {
    const api = fakeApi({ config: missing }, {
      chooseFolder: async () => '/picked',
      saveSettings: vi.fn(async (settings) => ({ ...bootOf({ config: { ...missing, path: '/picked' } }), settings })),
    });
    render(<App api={api} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Choose config folder' }));
    expect(await screen.findByText(/\/picked has no harness\.toml\./)).toBeTruthy();
    expect(screen.getByText(new RegExp(HARNESS_LINE))).toBeTruthy();
  });

  it('choosing the same folder again changes nothing on the screen', async () => {
    const api = fakeApi({ config: missing }, { chooseFolder: async () => PATH });
    render(<App api={api} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Choose config folder' }));
    await waitFor(() => expect(api.saveSettings).toHaveBeenCalled());
    expect(screen.getByRole('heading', { name: "Choose Labmate's config folder" })).toBeTruthy();
  });
});

describe('the setup screen, for an invalid config', () => {
  it('names the folder and the next step, and offers Try again as the accent button', async () => {
    render(<App api={fakeApi({ config: invalid })} />);
    expect(await screen.findByRole('heading', { name: "Labmate couldn't read its config" })).toBeTruthy();
    expect(screen.getByText(invalid.message)).toBeTruthy();
    expect(screen.getByText(`The file is in ${PATH}. Fix it and press Try again, or choose another folder.`)).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Try again' }).className).toContain('primary-button');
    expect(screen.getByRole('button', { name: 'Choose config folder' }).className).toContain('secondary-button');
  });

  it('Try again with the same result says so for a moment', async () => {
    render(<App api={fakeApi({ config: invalid })} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Try again' }));
    expect(await screen.findByText('Still the same.')).toBeTruthy();
    await waitFor(() => expect(screen.queryByText('Still the same.')).toBeNull(), { timeout: 4000 });
  });

  it('Try again reads the config again, and the window opens once it is valid', async () => {
    let reads = 0;
    const api = fakeApi({ config: invalid }, {
      bootstrap: vi.fn(async () => (reads++ === 0 ? bootOf({ config: invalid }) : bootOf({ list: [info('a', { title: 'Fixed chat' })] }))),
    });
    render(<App api={api} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Try again' }));
    expect(await screen.findByText('Fixed chat')).toBeTruthy();
    expect(screen.queryByRole('heading', { name: "Labmate couldn't read its config" })).toBeNull();
  });
});

describe('a config that came from LABMATE_CONFIG', () => {
  it('shows no folder button, and says why', async () => {
    render(<App api={fakeApi({ config: { ...missing, from_env: true } })} />);
    expect(await screen.findByText("The folder comes from the LABMATE_CONFIG variable, so it can't be changed here.")).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Choose config folder' })).toBeNull();
  });

  it('an invalid one too', async () => {
    render(<App api={fakeApi({ config: { ...invalid, from_env: true } })} />);
    expect(await screen.findByText("The folder comes from the LABMATE_CONFIG variable, so it can't be changed here.")).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Choose config folder' })).toBeNull();
  });
});

describe('a cancelled choice and the start-up failure', () => {
  it('a cancelled choice changes nothing', async () => {
    const api = fakeApi({ config: missing });
    render(<App api={api} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Choose config folder' }));
    await waitFor(() => expect(api.chooseFolder).toHaveBeenCalled());
    expect(api.saveSettings).not.toHaveBeenCalled();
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
    const { container } = render(
      <ApiProvider api={fakeApi({})}>
        <StoreProvider>
          <StartNotice />
        </StoreProvider>
      </ApiProvider>,
    );
    expect(container.textContent).toBe('');
  });
});

describe('what the setup screen claims', () => {
  it('a choice that could not be saved does not say the folder has no harness.toml', async () => {
    const api = fakeApi({ config: missing }, {
      chooseFolder: async () => '/picked',
      saveSettings: vi.fn(async () => Promise.reject(new Error('Settings could not be saved.'))),
    });
    render(<App api={api} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Choose config folder' }));
    await screen.findByText('Settings could not be saved.');
    expect(screen.queryByText(/\/picked has no harness\.toml/)).toBeNull();
  });

  it('a config from LABMATE_CONFIG that cannot be read does not offer to choose another folder', async () => {
    render(<App api={fakeApi({ config: { ...invalid, from_env: true } })} />);
    const small = await screen.findByText(/The file is in/);
    expect(small.textContent).toBe(`The file is in ${PATH}. Fix it and press Try again.`);
  });

  it('the small lines are the quiet ones', async () => {
    render(<App api={fakeApi({ config: missing })} />);
    const small = await screen.findByText(`It looked in ${PATH}.`);
    expect(small.className).toBe('setup-small');
    const css = (await import('node:fs')).readFileSync('src/styles/shell.css', 'utf8');
    const rule = /\.setup-small\s*\{([^}]*)\}/.exec(css)?.[1] ?? '';
    expect(rule).toContain('font-size: var(--text-meta)');
    expect(rule).toContain('color: var(--text-3)');
  });
});
