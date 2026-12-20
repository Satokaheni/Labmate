// @vitest-environment jsdom
// Config trouble after the setup is done: where it is, what to do, and that Try again says something.
import './popoverShim';
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { ApiProvider } from '../api/context';
import { StoreProvider } from '../state/context';
import { Composer } from './Composer';
import { boot, fakeApi } from './fakeApi';

afterEach(cleanup);
const PATH = '/Users/z/harness/config';

async function mount(config: object) {
  const api = fakeApi({ bootstrap: async () => boot({ config } as never) });
  render(
    <ApiProvider api={api}>
      <StoreProvider>
        <Composer />
      </StoreProvider>
    </ApiProvider>,
  );
  await act(async () => {});
  return api;
}

describe('a config that goes missing or breaks later', () => {
  it('a missing one names its folder', async () => {
    await mount({ state: 'missing', path: PATH, from_env: false });
    expect((await screen.findByRole('alert')).textContent).toContain(`Labmate's config folder ${PATH} has no harness.toml.`);
  });

  it('a broken one names its file and says the folder', async () => {
    await mount({ state: 'invalid', path: PATH, message: 'harness.toml has a mistake at line 12.', from_env: false });
    const text = (await screen.findByRole('alert')).textContent ?? '';
    expect(text).toContain('harness.toml has a mistake at line 12.');
    expect(text).toContain(PATH);
  });

  it('Try again is never silent: when nothing changed it says so', async () => {
    await mount({ state: 'missing', path: PATH, from_env: false });
    fireEvent.click(await screen.findByRole('button', { name: 'Try again' }));
    await waitFor(() => expect(screen.getByRole('alert').textContent).toContain('Still the same.'));
  });

  it('Try again after a different mistake shows the new one, not "Still the same."', async () => {
    let n = 0;
    const bad = (line: number) => ({ state: 'invalid', path: PATH, message: `harness.toml has a mistake at line ${line}.`, from_env: false });
    const api = fakeApi({ bootstrap: async () => boot({ config: (n++ === 0 ? bad(3) : bad(40)) as never }) });
    render(
      <ApiProvider api={api}>
        <StoreProvider>
          <Composer />
        </StoreProvider>
      </ApiProvider>,
    );
    await act(async () => {});
    fireEvent.click(await screen.findByRole('button', { name: 'Try again' }));
    await waitFor(() => expect(screen.getByRole('alert').textContent).toContain('line 40'));
    expect(screen.getByRole('alert').textContent).not.toContain('Still the same.');
  });

  it('the model pill says No model while the config is broken', async () => {
    await mount({ state: 'missing', path: PATH, from_env: false });
    expect(await screen.findByRole('button', { name: /No model/ })).toBeTruthy();
  });
});
