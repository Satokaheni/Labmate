// Saving the settings: one save at a time. Settings changed while one is in flight go out after it,
// as one save. A save that fails is reported, and a newer change still goes out.
import type { Api } from '../api/types';
import type { Settings } from '../bindings/Settings';
import { errorText } from './helpers';
import type { StoreState } from './model';

export function createSettingsSaver(api: Api, get: () => StoreState, set: (next: StoreState) => void) {
  let latest: Settings | null = null;
  /** What the engine last confirmed: a choice that could not be saved goes back to it. */
  let confirmed: Settings | null = null;
  let desired: Settings | null = null;
  let saving: Promise<void> | null = null;

  async function drain(): Promise<void> {
    try {
      while (desired) {
        const next = desired;
        desired = null;
        try {
          const boot = await api.saveSettings(next);
          confirmed = boot.settings;
          if (!desired) set({ ...get(), bootstrap: boot, settingsError: null });
        } catch (e) {
          const boot = get().bootstrap;
          // The failed choice is not kept for a later save either, unless a newer one is on its way.
          if (!desired) latest = null;
          set({ ...get(), settingsError: errorText(e), bootstrap: boot && confirmed && !desired ? { ...boot, settings: confirmed } : boot });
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
      const boot = get().bootstrap;
      if (!boot) return Promise.resolve();
      confirmed ??= boot.settings;
      latest = { ...(latest ?? boot.settings), ...patch };
      // The choice holds from this moment: the pill shows it, and a message sent before the save is back runs with it.
      set({ ...get(), bootstrap: { ...boot, settings: latest } });
      desired = latest;
      saving ??= drain();
      return saving;
    },
  };
}
