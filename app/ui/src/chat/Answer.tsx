// The answer, or a step's text. Finished blocks are Markdown and parse once. The block still arriving
// is drawn as Markdown too, as its text grows: an open fence shows as a code frame, an open formula as
// its source, and a bare address stays plain until it is finished. Long text is redrawn at most every
// 100 ms (over 2,000 characters) or 500 ms (over 8,000), and the last text is drawn at once when the
// answer ends.
import { useEffect, useMemo, useRef, useState } from 'react';
import { holdBack, openFence, openMath, splitBlocks } from './blocks';
import { CodeBlock } from './CodeBlock';
import { Markdown } from './Markdown';
import styles from './Answer.module.css';

/** How long a text is redrawn at most, by its length. Short text is drawn every time it changes. */
function intervalFor(length: number): number {
  if (length > 8000) return 500;
  if (length > 2000) return 100;
  return 0;
}

/**
 * The text as it may be drawn now. While live and long, it is redrawn at most once per interval: a
 * change schedules the redraw for the interval after the last one, and the timer is cleared when the
 * text changes again or the component goes away. Otherwise the text is drawn as it is.
 */
export function useThrottled(text: string, live: boolean): string {
  const delay = live ? intervalFor(text.length) : 0;
  const [shown, setShown] = useState(text);
  const lastDrawn = useRef(0);

  useEffect(() => {
    if (delay === 0) return;
    const wait = Math.max(0, lastDrawn.current + delay - Date.now());
    const id = setTimeout(() => {
      lastDrawn.current = Date.now();
      setShown(text);
    }, wait);
    return () => clearTimeout(id);
  }, [text, delay]);

  return delay === 0 ? text : shown;
}

/**
 * The block still arriving. A fence it has opened is a code frame, and an open formula its source;
 * what comes before either is Markdown. Anything else is Markdown.
 */
function Tail({ text }: { text: string }) {
  const fence = openFence(text);
  if (fence) {
    return (
      <>
        {fence.before.trim() !== '' && <Markdown text={fence.before} unfinished />}
        <CodeBlock lang={fence.lang} code={fence.code} plain />
      </>
    );
  }
  const math = openMath(text);
  if (math) {
    return (
      <>
        {math.before.trim() !== '' && <Markdown text={math.before} unfinished />}
        <div className={styles.openMath}>{math.source}</div>
      </>
    );
  }
  return <Markdown text={text} unfinished />;
}

export function Answer({ text, streaming }: { text: string; streaming: boolean }) {
  const shown = useThrottled(text, streaming);
  const split = useMemo(() => (streaming ? splitBlocks(shown) : null), [shown, streaming]);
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
      {split.tail && <Tail text={holdBack(split.tail)} />}
    </div>
  );
}
