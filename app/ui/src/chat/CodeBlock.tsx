// A fenced block: its language, a Copy button that copies the code exactly, and the code itself,
// highlighted once the highlighter has loaded. Long lines scroll inside the block.
import { useEffect, useState, useRef } from 'react';
import { cachedHighlight, highlight } from './highlight';
import styles from './CodeBlock.module.css';

/** How long `Copied` stays after a copy. */
const COPIED_MS = 1500;

export function CodeBlock({ lang, code }: { lang: string; code: string }) {
  const [html, setHtml] = useState<string | undefined>(() => cachedHighlight(lang, code));
  const [copied, setCopied] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);

  useEffect(() => {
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
  }, [lang, code]);

  useEffect(() => () => clearTimeout(timer.current), []);

  function copy() {
    void navigator.clipboard.writeText(code);
    setCopied(true);
    clearTimeout(timer.current);
    timer.current = setTimeout(() => setCopied(false), COPIED_MS);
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
