// What must be true when a random session is over: nothing typed lost or doubled, no run or queue
// stranded, and what is shown equal to what a reopen would show.
import { apply } from './reducer';
import type { StoreState } from './model';
import type { Conv } from './sessions.world';
import { emptyChat, type Chat } from './types';

export interface Outcome {
  state: StoreState;
  convs: Record<string, Conv>;
  /** The goals the engine took, and every text the user typed. */
  accepted: string[];
  typedAll: string[];
  /** Texts that were in a chat the user deleted. */
  discarded: Set<string>;
  bad: string[];
}

export function judge({ state: st, convs, accepted, typedAll, discarded, bad }: Outcome): void {
  const strip = (c: Chat) => JSON.stringify(c.turns.map(({ saved: _saved, ...t }) => t));
  for (const c of Object.values(convs)) {
    const v = st.chats[c.id];
    if (c.deleted) {
      if (v) bad.push('deleted came back');
      continue;
    }
    if (c.run) bad.push(`stranded: gate=${c.run.gate} running=${v?.running} card=${!!v?.approval}`);
    if (!v) {
      if (c.stored.length && !c.id.startsWith('old')) bad.push('no chat');
      continue;
    }
    if (v.running && !c.run) bad.push('stuck running');
    if (v.pending !== null) bad.push('pending left');
    if (v.queue.length) bad.push('queue left');
    const reopened = apply({ ...emptyChat(c.id), running: true }, c.stored);
    if (c.stored.length && !c.run && strip(v) !== strip(reopened)) {
      bad.push(`differs${v.turns.length ? '' : ' (no turns)'}`);
    }
  }
  // Every text typed is sent once, or held once, or went with a chat the user deleted.
  const held = JSON.stringify([
    Object.values(st.chats).map((c) => [c.draft, c.queue, c.pending]),
    Object.values(st.fresh).map((f) => [f.draft, f.pending, f.queue]),
  ]);
  for (const t of typedAll) {
    const sent = accepted.filter((g) => g.includes(t)).length;
    const kept = held.split(t).length - 1;
    if (sent + kept === 0 && !discarded.has(t)) bad.push(`LOST ${t}`);
    if (sent > 1) bad.push(`SENT ${sent}x ${t}`);
    if (sent + kept > 1 && sent < 2) bad.push(`TWICE ${t} sent=${sent} held=${kept}`);
  }
}
