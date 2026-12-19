// Helpers for the state tests: fixtures as typed envelopes, and seeded random splits, so a
// failing split can be run again.
import type { UiEnvelope } from '../bindings/UiEnvelope';
import { FIXTURE_NAMES } from '../api/fixtures';

export { FIXTURE_NAMES };

// Tests read every fixture at once; the app reads them lazily (see api/fixtures.ts).
const eager = import.meta.glob<UiEnvelope[]>('../fixtures/*.json', { eager: true, import: 'default' });

export function fixture(name: string): UiEnvelope[] {
  const path = Object.keys(eager).find((p) => p.endsWith(`/${name}.json`));
  if (!path) throw new Error(`no fixture named ${name}`);
  return eager[path];
}

/** The stored events only, as a reopened chat gets them. */
export const storedOnly = (events: UiEnvelope[]) => events.filter((e) => e.seq !== null);

/** A small deterministic generator (mulberry32). */
export function seeded(seed: number): () => number {
  let s = seed >>> 0;
  return () => {
    s = (s + 0x6d2b79f5) >>> 0;
    let t = s;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** Cuts `items` into consecutive batches of random sizes from 1 to `max`. */
export function randomBatches<T>(items: T[], rng: () => number, max = 7): T[][] {
  const out: T[][] = [];
  let i = 0;
  while (i < items.length) {
    const size = 1 + Math.floor(rng() * max);
    out.push(items.slice(i, i + size));
    i += size;
  }
  return out;
}
