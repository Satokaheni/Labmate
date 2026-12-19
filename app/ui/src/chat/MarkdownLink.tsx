// A link in an answer. It is a button that asks the engine to open the address, so nothing in the
// view navigates: not a click, a middle click or a ⌘-click.
import type { ReactNode } from 'react';
import { useApi } from '../api/context';
import { safeHref } from './links';
import styles from './Markdown.module.css';

/** The text of a link's children, when they are only text. */
function textOf(n: ReactNode): string {
  if (typeof n === 'string' || typeof n === 'number') return String(n);
  if (Array.isArray(n)) return n.map(textOf).join('');
  return '';
}

export function MarkdownLink({ href, children }: { href?: string; children?: ReactNode }) {
  const api = useApi();
  const target = safeHref(href);
  if (target === null) return <span>{children}</span>;
  // The real address shows on hover when the link text says something else.
  const title = textOf(children) === target ? undefined : target;
  return (
    <button type="button" className={styles.link} title={title} onClick={() => void api.openLink(target)}>
      {children}
    </button>
  );
}

/** An image is never loaded: it becomes a link with its alt text, or its address. */
export function MarkdownImage({ src, alt }: { src?: string; alt?: string }) {
  const label = alt && alt.trim() !== '' ? alt : (src ?? '');
  return <MarkdownLink href={src}>{label}</MarkdownLink>;
}
