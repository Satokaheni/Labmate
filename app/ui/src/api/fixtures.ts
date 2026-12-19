// The recorded runs, as the view gets them. Each file is one conversation's stored and live
// events, in the order they were drawn.
import type { UiEnvelope } from '../bindings/UiEnvelope';

// Each file loads only when asked for, so a replay costs nothing in the normal app.
const loaders = import.meta.glob<UiEnvelope[]>('../fixtures/*.json', { import: 'default' });

const nameOf = (path: string) => path.split('/').pop()!.replace(/\.json$/, '');

export const FIXTURE_NAMES: string[] = Object.keys(loaders).map(nameOf).sort();

export async function loadFixture(name: string): Promise<UiEnvelope[]> {
  const path = Object.keys(loaders).find((p) => nameOf(p) === name);
  if (!path) throw new Error(`no fixture named ${name}`);
  return loaders[path]();
}
