// The shimmering status while the loop works. Its clock ticks in this component alone, so the
// rest of the turn does not re-render each second; it stops while an approval waits.
import { memo, useEffect, useState } from 'react';
import { formatSeconds } from './format';
import rows from './rows.module.css';
import styles from './RunningLine.module.css';

function RunningLineImpl({ startedAt, answering, paused }: { startedAt: number; answering: boolean; paused: boolean }) {
  const [now, setNow] = useState(() => Date.now() / 1000);
  useEffect(() => {
    if (paused) return;
    setNow(Date.now() / 1000);
    const id = setInterval(() => setNow(Date.now() / 1000), 1000);
    return () => clearInterval(id);
  }, [paused]);

  if (paused) {
    return (
      <div data-row="running" className={rows.line}>
        <span className={styles.label}>Waiting for your answer</span>
      </div>
    );
  }
  const label = answering ? 'Writing the answer' : 'Working';
  return (
    <div data-row="running" className={rows.line}>
      <span className={rows.shimmer}>{`${label} · ${formatSeconds(now - startedAt)}`}</span>
    </div>
  );
}

export const RunningLine = memo(RunningLineImpl);
