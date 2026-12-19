// A link in an answer. It is a button that asks the engine to open the address, so nothing in the
// view navigates: not a click, a middle click or a ⌘-click.
import { createContext, useContext, useState, type ReactNode } from 'react';
import { useApi } from '../api/context';
import { safeHref } from './links';
import styles from './Markdown.module.css';

/** The text of a link's children, when they are only text. */
function textOf(n: ReactNode): string {
  if (typeof n === 'string' || typeof n === 'number') return String(n);
  if (Array.isArray(n)) return n.map(textOf).join('');
  return '';
}

/** Set inside a link: an image there is its alt text, so one click opens one address. */
const InLink = createContext(false);

export function MarkdownLink({ href, children }: { href?: string; children?: ReactNode }) {
  const api = useApi();
  const [failed, setFailed] = useState(false);
  const target = safeHref(href);
  if (target === null) return <span>{children}</span>;
  // The real address shows on hover when the link text says something else.
  const title = textOf(children) === target ? undefined : target;
  const open = () => {
    setFailed(false);
    Promise.resolve(api.openLink(target)).catch(() => setFailed(true));
  };
  return (
    <>
      <button type="button" className={styles.link} title={title} onClick={open}>
        <InLink.Provider value={true}>{children}</InLink.Provider>
      </button>
      {failed && <span className={styles.linkFailed}>Couldn't open the link</span>}
    </>
  );
}

/** An image is never loaded: it becomes a link with its alt text, or its address. */
export function MarkdownImage({ src, alt }: { src?: string; alt?: string }) {
  const inLink = useContext(InLink);
  const label = alt && alt.trim() !== '' ? alt : (src ?? '');
  if (inLink) return <span>{label}</span>;
  return <MarkdownLink href={src}>{label}</MarkdownLink>;
}
