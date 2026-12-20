// The folder of what is on screen: the open chat's, or the open fresh chat's. '' when it has none,
// undefined when nothing is open.
import type { StoreState } from '../state/model';

export function openFolder(s: StoreState): string | undefined {
  const open = s.open;
  if (open.kind === 'chat') return s.list.find((c) => c.id === open.id)?.workspace;
  return s.fresh[open.token]?.workspace;
}
