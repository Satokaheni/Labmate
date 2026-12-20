// The folder of what is on screen: the open chat's, or the open fresh chat's. '' when it has none,
// undefined when nothing is open.
import type { StoreState } from '../state/model';

export function openFolder(s: StoreState): string | undefined {
  const open = s.open;
  if (open.kind === 'chat') {
    const chat = s.list.find((c) => c.id === open.id);
    // A folder that is gone is not offered: a new chat then starts in the default folder.
    return chat?.workspace_exists === false ? undefined : chat?.workspace;
  }
  return s.fresh[open.token]?.workspace;
}
