// Saving the settings: one save at a time. Settings changed while one is in flight go out after it,
// as one save. A save that fails is reported, and a newer change still goes out.
import type { Api } from '../api/types';
import type { Settings } from '../bindings/Settings';
import { errorText } from './helpers';
import type { StoreState } from './model';

export function createSettingsSaver(api: Api, get: () => StoreState, set: (next: StoreState) => void) {
  let latest: Settings | null = null;
  let desired: Settings | null = null;
  let saving: Promise<void> | null = null;

  async function drain(): Promise<void> {
    try {
      while (desired) {
        const next = desired;
        desired = null;
        try {
          const boot = await api.saveSettings(next);
          if (!desired) set({ ...get(), bootstrap: boot, settingsError: null });
        } catch (e) {
          set({ ...get(), settingsError: errorText(e) });
        }
      }
    } finally {
      saving = null;
    }
  }

  return {
    /** The settings as last chosen, even while their save is still going. */
    latest: () => latest,
    save(patch: Partial<Settings>): Promise<void> {
      const base = latest ?? get().bootstrap?.settings;
      if (!base) return Promise.resolve();
      latest = { ...base, ...patch };
      desired = latest;
      saving ??= drain();
      return saving;
    },
  };
}
