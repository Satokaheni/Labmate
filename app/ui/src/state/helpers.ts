// Small pure helpers the store uses: the run defaults from the settings, the draft a failed send
// gives back, and the stored-event dedupe.
import type { Bootstrap } from '../bindings/Bootstrap';
import type { StartArgs } from '../bindings/StartArgs';
import type { UiEnvelope } from '../bindings/UiEnvelope';

const MODES: Array<StartArgs['mode']> = ['read-only', 'workspace-write', 'full-access'];

/** The model, budget and mode a send uses when the chat does not say: the saved settings first. */
export function runDefaults(boot: Bootstrap | null): Pick<StartArgs, 'model' | 'turn_budget' | 'mode'> {
  const settings = boot?.settings;
  const config = boot?.config.state === 'ready' ? boot.config : undefined;
  const mode = settings?.mode ?? config?.default_mode ?? 'workspace-write';
  return {
    model: settings?.model ?? config?.default_model ?? '',
    turn_budget: settings?.turn_budget ?? null,
    mode: (MODES as string[]).includes(mode) ? (mode as StartArgs['mode']) : 'workspace-write',
  };
}

/** The text a failed send gives back, in front of whatever the user has typed since. */
export function restoreDraft(text: string, draft: string): string {
  return draft.trim() === '' ? text : `${text}\n\n${draft}`;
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
