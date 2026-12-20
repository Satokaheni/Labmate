// Small pure helpers the store uses: the run defaults from the settings, and the stored-event dedupe.
import type { Bootstrap } from '../bindings/Bootstrap';
import type { StartArgs } from '../bindings/StartArgs';
import type { RunSettings } from './types';
import type { UiEnvelope } from '../bindings/UiEnvelope';

const MODES: Array<StartArgs['mode']> = ['read-only', 'workspace-write', 'full-access'];

/** The model, budget and mode a send uses when the chat does not say: the saved settings first. */
export function runDefaults(boot: Bootstrap | null): RunSettings {
  const settings = boot?.settings;
  const config = boot?.config.state === 'ready' ? boot.config : undefined;
  const mode = settings?.mode ?? config?.default_mode ?? 'workspace-write';
  // A saved model that models.toml no longer defines is the config's default, as the engine treats it.
  const saved = settings?.model ?? null;
  const model = saved !== null && (!config || config.models.some((m) => m.name === saved)) ? saved : (config?.default_model ?? saved ?? '');
  // The thinking budget goes out only for a model that takes one; the saved budget itself stays.
  const canSetBudget = config?.models.find((m) => m.name === model)?.can_set_budget ?? false;
  return {
    model,
    turn_budget: canSetBudget ? (settings?.turn_budget ?? null) : null,
    mode: (MODES as string[]).includes(mode) ? (mode as StartArgs['mode']) : 'workspace-write',
  };
}

export function findLast<T>(items: T[], pred: (item: T) => boolean): number {
  for (let i = items.length - 1; i >= 0; i--) if (pred(items[i])) return i;
  return -1;
}

export function errorText(e: unknown): string {
  if (typeof e === 'string') return e;
  if (e instanceof Error) return e.message;
  return 'Something went wrong.';
}

/**
 * Drops stored events a chat has already applied (same session, same or lower seq), and records
 * the new highest seq per session. Live events always pass.
 */
export function freshEvents(seen: Map<string, number>, envelopes: UiEnvelope[]): UiEnvelope[] {
  const out: UiEnvelope[] = [];
  for (const e of envelopes) {
    if (e.seq !== null) {
      const last = seen.get(e.session) ?? 0;
      if (e.seq <= last) continue;
      seen.set(e.session, e.seq);
    }
    out.push(e);
  }
  return out;
}
