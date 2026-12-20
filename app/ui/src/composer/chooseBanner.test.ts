import { describe, expect, it } from 'vitest';
import { chooseBanner, type BannerInputs } from './chooseBanner';

const NONE: BannerInputs = {
  notice: null,
  storeError: null,
  storeRetry: false,
  settingsError: null,
  folderError: null,
  configError: null,
  blocked: null,
  canStartInFolder: false,
  setupMessage: null,
};

describe('chooseBanner', () => {
  it('shows nothing when nothing is wrong', () => {
    expect(chooseBanner(NONE)).toBeNull();
  });

  it('puts the model check first, then the store error, the settings, the folder, the config', () => {
    const all: BannerInputs = { ...NONE, notice: 'n', storeError: 's', settingsError: 'set', folderError: 'f', configError: 'c', blocked: 'b', setupMessage: 'u' };
    const order: string[] = [];
    let rest = { ...all };
    for (;;) {
      const choice = chooseBanner(rest);
      if (!choice) break;
      order.push(choice.message);
      const key = { n: 'notice', s: 'storeError', set: 'settingsError', f: 'folderError', c: 'configError', b: 'blocked', u: 'setupMessage' }[choice.message] as keyof BannerInputs;
      rest = { ...rest, [key]: null };
    }
    expect(order).toEqual(['n', 's', 'set', 'f', 'c', 'b', 'u']);
  });

  it('offers Retry on the model check always, and on a store error only when sending again makes sense', () => {
    expect(chooseBanner({ ...NONE, notice: 'x' })).toMatchObject({ retry: 'send', close: 'notice' });
    expect(chooseBanner({ ...NONE, storeError: 'x', storeRetry: true })).toMatchObject({ retry: 'send', close: 'store' });
    expect(chooseBanner({ ...NONE, storeError: 'x' })?.retry).toBeUndefined();
  });

  it('a blocked chat has no Close; its button starts a chat in the folder only when that is possible', () => {
    expect(chooseBanner({ ...NONE, blocked: 'b', canStartInFolder: true })).toEqual({ message: 'b', action: 'new-chat-in-folder' });
    expect(chooseBanner({ ...NONE, blocked: 'b' })).toEqual({ message: 'b', action: undefined });
  });

  it('a missing config says Try again and has no Close', () => {
    expect(chooseBanner({ ...NONE, setupMessage: 'u' })).toEqual({ message: 'u', retry: 'config', retryLabel: 'Try again' });
  });
});
