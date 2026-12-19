// How a turn ended, in one line: the outcome, the time, the tool calls, the guard refusals and the
// tokens. A cancelled run says only Stopped.
import { endHead, formatSeconds, formatTokens, guardRefusalCount, toolCount } from './format';
import type { End } from '../state/types';
import styles from './EndLine.module.css';

const STOPPED = new Set(['cancelled', 'stopped']);

export function EndLine({ end }: { end: End }) {
  if (STOPPED.has(end.status)) {
    return (
      <div data-row="end" className={styles.end}>
        <span data-dot="stopped" className={styles.dot} aria-hidden="true" />
        <span>Stopped</span>
      </div>
    );
  }
  const parts = [
    `${endHead(end.status)} in ${formatSeconds(end.elapsedS)}`,
    toolCount(end.toolCalls),
    ...(end.guardRefusals > 0 ? [guardRefusalCount(end.guardRefusals)] : []),
    `${formatTokens(end.tokens)} tokens`,
  ];
  return (
    <div data-row="end" className={styles.end}>
      <span data-dot={end.status === 'done' ? 'ok' : end.status === 'model_error' ? 'error' : 'guard'} className={styles.dot} aria-hidden="true" />
      <span>{parts.join(' · ')}</span>
    </div>
  );
}

/** A turn that is not running and has no end: the view says so instead of guessing. */
export function NoEnd() {
  return (
    <div data-row="end" className={styles.end}>
      <span data-dot="none" className={styles.dot} aria-hidden="true" />
      <span>No end recorded</span>
    </div>
  );
}
