// Messages sent during a run, waiting their turn. Each row is the message's first line and a
// button to take it out of the queue.
import { firstLine } from '../shared/text';
import styles from './notices.module.css';

interface QueueListProps {
  queue: string[];
  onRemove?: (index: number) => void;
}

export function QueueList({ queue, onRemove }: QueueListProps) {
  return (
    <ul className={styles.queue} aria-label="Queued messages">
      {queue.map((text, i) => {
        const line = firstLine(text);
        return (
          <li key={`${i}:${text}`} data-row="queued" className={styles.queueRow}>
            <span className={styles.queueText}>{line}</span>
            {onRemove && (
            <button type="button" className={styles.close} aria-label={`Remove queued message: ${line}`} onClick={() => onRemove(i)}>
              ×
            </button>
            )}
          </li>
        );
      })}
    </ul>
  );
}
