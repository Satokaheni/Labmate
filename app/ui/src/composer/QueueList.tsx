// Messages sent during a run, waiting their turn. Each row is the message's first line and a
// button to take it out of the queue. A message that will run in a different mode from the one the
// pill shows says so, in words: it keeps the mode it was sent with.
import type { StartArgs } from '../bindings/StartArgs';
import { firstLine } from '../shared/text';
import type { Queued } from '../state/types';
import { modeLabel } from './labels';
import styles from './notices.module.css';

interface QueueListProps {
  queue: Queued[];
  /** The mode the pill shows now. */
  pillMode: StartArgs['mode'];
  onRemove?: (index: number) => void;
}

export function QueueList({ queue, pillMode, onRemove }: QueueListProps) {
  return (
    <ul className={styles.queue} aria-label="Queued messages">
      {queue.map(({ text, run }, i) => {
        const line = firstLine(text);
        return (
          <li key={`${i}:${text}`} data-row="queued" className={styles.queueRow}>
            <span className={styles.queueText}>{line}</span>
            {run.mode !== pillMode && (
              <span className={styles.queueMode} data-mode={run.mode}>
                {run.mode === 'full-access' && <span className={styles.modeDot} data-dot="warn" aria-hidden="true" />}
                {modeLabel(run.mode)}
              </span>
            )}
            {onRemove && (
              <button type="button" className={styles.close} aria-label={`Remove queued message: ${line}`} onClick={(e) => {
                  // Nothing that does something else lands under the second click of a double click.
                  if (e.detail <= 1) onRemove(i);
                }}>
                ×
              </button>
            )}
          </li>
        );
      })}
    </ul>
  );
}
