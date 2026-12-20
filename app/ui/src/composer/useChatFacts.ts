// What the input box reads of the open chat. Each field is its own read, so the box is drawn again
// only when one of them changes, not for every piece of a streaming answer.
import { useSelected } from '../state/hooks';
import type { Turn } from '../state/types';

function lastCalled(turns: Turn[] | undefined): Turn | undefined {
  for (let i = (turns?.length ?? 0) - 1; i >= 0; i--) if (turns![i].lastCall) return turns![i];
  return undefined;
}

export function useChatFacts(id: string) {
  const present = useSelected((s) => s.chats[id] !== undefined);
  const draft = useSelected((s) => s.chats[id]?.draft);
  const running = useSelected((s) => s.chats[id]?.running);
  const approval = useSelected((s) => s.chats[id]?.approval);
  const queue = useSelected((s) => s.chats[id]?.queue);
  const pending = useSelected((s) => s.chats[id]?.pending);
  const error = useSelected((s) => s.chats[id]?.error);
  const retry = useSelected((s) => s.chats[id]?.retry);
  const blockedReason = useSelected((s) => s.chats[id]?.blockedReason);
  const lastGoal = useSelected((s) => s.chats[id]?.turns.at(-1)?.goal);
  // The meter reads the last call that was made, and the window of the model that made it.
  const lastCall = useSelected((s) => lastCalled(s.chats[id]?.turns)?.lastCall);
  const lastModel = useSelected((s) => lastCalled(s.chats[id]?.turns)?.model);
  if (!present) return undefined;
  return { draft, running, approval, queue, pending, error, retry, blockedReason, lastGoal, lastCall, lastModel };
}
