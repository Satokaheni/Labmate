// What a finished turn does to a chat's queue. A turn that ended `done` sends the next queued
// message, with the settings it was queued with; any other ending (or none) gathers the queue into
// the draft as plain text, so nothing is sent without the user having read it, and the settings
// are dropped: the next Send reads the pill again.
import type { Queued } from './types';

export interface QueueStep {
  queue: Queued[];
  draft: string;
  /** The next message to send, if the queue moves on. */
  send: Queued | null;
}

/** The queued texts, in order, above what is typed. */
export function gatherText(texts: string[], draft: string): string {
  const gathered = texts.join('\n\n');
  return draft ? `${gathered}\n\n${draft}` : gathered;
}

export function afterRunClosed(state: { queue: Queued[]; draft: string }, status: string | undefined): QueueStep {
  if (state.queue.length === 0) return { queue: [], draft: state.draft, send: null };
  if (status === 'done') return { queue: state.queue.slice(1), draft: state.draft, send: state.queue[0] };
  return { queue: [], draft: gatherText(state.queue.map((q) => q.text), state.draft), send: null };
}
