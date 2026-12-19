// The model's reasoning, as one line: a live excerpt, how long it took, and the full text on click.
import { memo, useState } from 'react';
import { Asterisk } from 'lucide-react';
import { formatSeconds, thinkExcerpt } from './format';
import rows from './rows.module.css';
import styles from './ThinkRow.module.css';

function ThinkRowImpl({ text, ms, live }: { text: string; ms?: number; live: boolean }) {
  const [open, setOpen] = useState(false);
  const excerpt = thinkExcerpt(text, live);
  return (
    <div data-row="think" className={styles.think}>
      <button type="button" className={rows.button} aria-expanded={open} onClick={() => setOpen((o) => !o)}>
        <Asterisk aria-hidden="true" size={12} className={rows.glyph} />
        <span className={live ? `${rows.label} ${rows.shimmer}` : rows.label}>Think</span>
        {!open && <span className={live ? `${rows.excerpt} ${styles.live}` : rows.excerpt}>{excerpt}</span>}
        {ms !== undefined && <span className={rows.meta}>{formatSeconds(ms / 1000)}</span>}
      </button>
      {open && <div className={styles.full}>{text}</div>}
    </div>
  );
}

export const ThinkRow = memo(ThinkRowImpl);
