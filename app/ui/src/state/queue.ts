// What a finished turn does to a chat's queue. A turn that ended `done` sends the next queued
// message; any other ending (or none) gathers the queue into the draft, so nothing is sent
// without the user having read it.

export interface QueueStep {
  queue: string[];
  draft: string;
  /** The next message to send, if the queue moves on. */
  send: string | null;
}

export function afterRunClosed(state: { queue: string[]; draft: string }, status: string | undefined): QueueStep {
  if (state.queue.length === 0) return { queue: [], draft: state.draft, send: null };
  if (status === 'done') return { queue: state.queue.slice(1), draft: state.draft, send: state.queue[0] };
  const gathered = state.queue.join('\n\n');
  return { queue: [], draft: state.draft ? `${gathered}\n\n${state.draft}` : gathered, send: null };
}
