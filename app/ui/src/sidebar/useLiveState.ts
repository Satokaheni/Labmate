// The most telling state among some chats, for a row, a folded group's head and the collapsed rail:
// a question waiting for an answer beats a run, a run beats an error not yet seen, and that beats unread.
import { useSelected } from '../state/hooks';

export type LiveState = 'waiting' | 'running' | 'error' | 'unread';
const RANK: LiveState[] = ['waiting', 'running', 'error', 'unread'];

export function useLiveState(ids: string[] | null): LiveState | null {
  return useSelected((s) => {
    let best = RANK.length;
    for (const id of ids ?? Object.keys(s.chats)) {
      const c = s.chats[id];
      if (!c) continue;
      const mine = c.running && c.approval ? 0 : c.running ? 1 : c.errorUnseen ? 2 : c.unread ? 3 : RANK.length;
      if (mine < best) best = mine;
    }
    return RANK[best] ?? null;
  });
}
