// The answer, or a step's text. Finished blocks are markdown; the block still streaming is plain
// text, so the view does not re-parse the whole answer on every token.
import { useMemo } from 'react';
import { splitBlocks } from './blocks';
import { Markdown } from './Markdown';
import styles from './Answer.module.css';

export function Answer({ text, streaming }: { text: string; streaming: boolean }) {
  const split = useMemo(() => (streaming ? splitBlocks(text) : null), [text, streaming]);
  // A done block starts where the one before it ended, and never moves: that is its key.
  const starts = useMemo(() => {
    let at = 0;
    return (split?.done ?? []).map((block) => {
      const start = at;
      at += block.length;
      return start;
    });
  }, [split]);
  if (!text) return null;
  if (!split) {
    return (
      <div className={styles.stack}>
        <Markdown text={text} />
      </div>
    );
  }
  return (
    <div className={styles.stack}>
      {split.done.map((block, i) => (
        <Markdown key={starts[i]} text={block} />
      ))}
      {split.tail && <div className={styles.tail}>{split.tail}</div>}
    </div>
  );
}
