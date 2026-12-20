// The folder of what is on screen: the open chat's, or the open fresh chat's. '' when it has none,
// undefined when nothing is open.
import type { StoreState } from '../state/model';

export function openFolder(s: StoreState): string | undefined {
  const open = s.open;
  if (open.kind === 'chat') return s.list.find((c) => c.id === open.id)?.workspace;
  return s.fresh[open.token]?.workspace;
}

/** The folder a new chat starts in: the open folder, unless the open chat's folder is gone (then the default). */
export function newChatFolder(s: StoreState): string | undefined {
  const open = s.open;
  if (open.kind === 'chat') {
    const chat = s.list.find((c) => c.id === open.id);
    if (chat?.workspace_exists === false) return undefined;
  }
  return openFolder(s);
}
