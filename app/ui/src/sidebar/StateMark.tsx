// The small mark for a chat's state: a spinner for a run, a warning dot for a question waiting for an
// answer, a red one for an error not yet seen, an accent one for unread.
import type { LiveState } from './useLiveState';

const WORDS = { waiting: 'Waiting for your answer', running: 'Running', error: 'Has an error you have not seen', unread: 'Unread' } as const;

export function StateMark({ state }: { state: LiveState | null }) {
  if (state === null) return null;
  const word = WORDS[state];
  if (state === 'running') return <span role="status" aria-label={word} className="spinner" />;
  const cls = state === 'waiting' ? 'waiting-dot' : state === 'error' ? 'error-dot' : 'unread-dot';
  return <span role="img" aria-label={word} title={state === 'waiting' ? word : undefined} className={cls} />;
}
