// The answer, or a step's text. Finished blocks are Markdown and parse once. The block still arriving
// is drawn as Markdown too, as its text grows: an open fence is a code frame the parser draws in
// place, an open formula shows its source, and a bare address stays plain until it is finished. A long
// block is redrawn at most every 100 ms (over 2,000 characters) or 500 ms (over 8,000), by its own
// length; the last text is drawn at once when the answer ends.
import { useEffect, useMemo, useRef, useState } from 'react';
import { holdBack, openFence, openMath, splitBlocks } from './blocks';
import { Markdown } from './Markdown';
import styles from './Answer.module.css';

/** How long a block is redrawn at most, by its length. Short text is drawn every time it changes. */
function intervalFor(length: number): number {
  if (length > 8000) return 500;
  if (length > 2000) return 100;
  return 0;
}

/**
 * The block still arriving, as it may be drawn now. Short text, and the first text of a new block (the
 * `key` is where the block starts), is drawn as it is. A long block is redrawn at most once per
 * interval, and meanwhile the text really drawn last stays: it never goes back to something shorter.
 * The timer is cleared when the text changes again or the component goes away.
 */
export function useTail(tail: string, key: number, live: boolean): string {
  const delay = live ? intervalFor(tail.length) : 0;
  const [drawn, setDrawn] = useState({ key, text: tail });
  const lastDrawn = useRef(0);
  const fresh = delay === 0 || drawn.key !== key;
  if (fresh && (drawn.key !== key || drawn.text !== tail)) setDrawn({ key, text: tail });

  useEffect(() => {
    if (delay === 0) return;
    const wait = Math.max(0, lastDrawn.current + delay - Date.now());
    const id = setTimeout(() => {
      lastDrawn.current = Date.now();
      setDrawn({ key, text: tail });
    }, wait);
    return () => clearTimeout(id);
  }, [tail, key, delay]);

  return fresh ? tail : drawn.text;
}

/** The block still arriving: before an open formula Markdown, the formula as its source; else Markdown. */
function Tail({ text }: { text: string }) {
  const math = openMath(text);
  if (math) {
    return (
      <>
        {math.before.trim() !== '' && <Markdown text={math.before} unfinished />}
        <div className={styles.openMath}>{math.source}</div>
        {math.after.trim() !== '' && <Tail text={math.after} />}
      </>
    );
  }
  return <Markdown text={text} unfinished openFenceAt={openFence(text)?.start ?? null} />;
}

export function Answer({ text, streaming }: { text: string; streaming: boolean }) {
  const split = useMemo(() => (streaming ? splitBlocks(text) : null), [text, streaming]);
  const tail = useTail(split?.tail ?? '', text.length - (split?.tail.length ?? 0), streaming);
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
      {tail && <Tail text={holdBack(tail)} />}
    </div>
  );
}
