import { describe, expect, it } from 'vitest';
import { harness } from './storeHarness';

describe('choosing a folder', () => {
  it('sets the folder of the open fresh chat and saves it as the default', async () => {
    const h = harness({ chooseFolder: async () => '/work/api' });
    await h.store.start();
    await h.store.chooseFolder();
    const s = h.store.getState();
    expect(s.open.kind === 'fresh' && s.fresh[s.open.token].workspace).toBe('/work/api');
    expect(h.calls.saved.at(-1)?.workspace).toBe('/work/api');
  });

  it('a cancelled dialog changes nothing and says nothing', async () => {
    const h = harness({ chooseFolder: async () => null });
    await h.store.start();
    await h.store.chooseFolder();
    expect(h.store.getState().folderError).toBeNull();
    expect(h.calls.saved).toHaveLength(0);
  });

  it('a dialog that fails is the one folder error, and choosing again clears it', async () => {
    let fail = true;
    const h = harness({
      chooseFolder: async () => {
        if (fail) throw new Error('The dialog could not open.');
        return '/work/api';
      },
    });
    await h.store.start();
    await h.store.chooseFolder();
    expect(h.store.getState().folderError).toBe('The dialog could not open.');
    fail = false;
    await h.store.chooseFolder();
    expect(h.store.getState().folderError).toBeNull();
    h.store.dismissFolderError();
    expect(h.store.getState().folderError).toBeNull();
  });
});
