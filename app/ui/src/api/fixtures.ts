// The recorded runs, as the view gets them. Each file is one conversation's stored and live
// events, in the order they were drawn.
import type { UiEnvelope } from '../bindings/UiEnvelope';

const files = import.meta.glob<UiEnvelope[]>('../fixtures/*.json', { eager: true, import: 'default' });

const byName = new Map<string, UiEnvelope[]>();
for (const [path, events] of Object.entries(files)) {
  const name = path.split('/').pop()!.replace(/\.json$/, '');
  byName.set(name, events);
}

export const FIXTURE_NAMES: string[] = [...byName.keys()].sort();

export function loadFixture(name: string): UiEnvelope[] {
  const events = byName.get(name);
  if (!events) throw new Error(`no fixture named ${name}`);
  return events;
}
