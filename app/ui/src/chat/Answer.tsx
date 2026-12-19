// The answer, or a step's text. Finished blocks are markdown; the block still streaming is plain
// text, so the view does not re-parse the whole answer on every token.
import { useMemo } from 'react';
import { openFence, splitBlocks } from './blocks';
import { CodeBlock } from './CodeBlock';
import { Markdown } from './Markdown';
import styles from './Answer.module.css';

/** An unfinished paragraph up to this long is drawn as Markdown on every frame; longer stays plain. */
const MAX_TAIL_MARKDOWN = 2000;

/**
 * The block still arriving. A fence it has opened is drawn as a code frame with plain text, and what
 * comes before it as Markdown when it is short, so the words never show raw fence marks.
 */
function Tail({ text }: { text: string }) {
  const fence = openFence(text);
  if (fence) {
    return (
      <>
        {fence.before.trim() !== '' && <Tail text={fence.before} />}
        <CodeBlock lang={fence.lang} code={fence.code} plain />
      </>
    );
  }
  if (text.length <= MAX_TAIL_MARKDOWN) return <Markdown text={text} />;
  return <div className={styles.tail}>{text}</div>;
}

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
      {split.tail && <Tail text={split.tail} />}
    </div>
  );
}
