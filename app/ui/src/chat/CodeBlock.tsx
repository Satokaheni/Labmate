// A fenced block: its language, a Copy button that copies the code exactly, and the code itself,
// highlighted once the highlighter has loaded. Long lines scroll inside the block.
import { useEffect, useState, useRef } from 'react';
import { cachedHighlight, highlight } from './highlight';
import styles from './CodeBlock.module.css';

/** How long `Copied` stays after a copy. */
const COPIED_MS = 1500;

/**
 * `plain` draws the code without colour: a block still arriving is re-drawn on every frame, and
 * colouring it each time would cost more than it shows. It is coloured once it is finished.
 */
export function CodeBlock({ lang, code, plain = false }: { lang: string; code: string; plain?: boolean }) {
  const [html, setHtml] = useState<string | undefined>(() => (plain ? undefined : cachedHighlight(lang, code)));
  const [copied, setCopied] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);

  useEffect(() => {
    if (plain) return;
    let live = true;
    setHtml(cachedHighlight(lang, code));
    highlight(lang, code)
      .then((h) => {
        if (live && h) setHtml(h);
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [lang, code, plain]);

  useEffect(() => () => clearTimeout(timer.current), []);

  // Says Copied only once the clipboard has taken the code.
  function copy() {
    Promise.resolve()
      .then(() => navigator.clipboard.writeText(code))
      .then(() => {
        setCopied(true);
        clearTimeout(timer.current);
        timer.current = setTimeout(() => setCopied(false), COPIED_MS);
      })
      .catch(() => {});
  }

  return (
    <div className={styles.block}>
      <div className={styles.head}>
        <span>{lang || 'text'}</span>
        <button type="button" className={styles.copy} onClick={copy}>
          {copied ? 'Copied' : 'Copy'}
        </button>
      </div>
      {html ? (
        <div className={styles.highlighted} dangerouslySetInnerHTML={{ __html: html }} />
      ) : (
        <pre className={styles.plain}>
          <code>{code}</code>
        </pre>
      )}
    </div>
  );
}
