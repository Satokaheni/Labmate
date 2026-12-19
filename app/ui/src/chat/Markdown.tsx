// GitHub-flavoured markdown with maths. Raw HTML is shown as text (it is not parsed), links go
// through the engine, images are never loaded, and a fenced block is a CodeBlock.
import { memo, type ReactElement, type ReactNode } from 'react';
import ReactMarkdown, { type Components } from 'react-markdown';
import remarkGfm from 'remark-gfm';
import remarkMath from 'remark-math';
import rehypeKatex from 'rehype-katex';
import 'katex/dist/katex.min.css';
import { CodeBlock } from './CodeBlock';
import { MarkdownImage, MarkdownLink } from './MarkdownLink';
import styles from './Markdown.module.css';

const remarkPlugins = [remarkGfm, remarkMath];
// Maths from the answer can't load anything: no trust, and size and expansion are capped.
const rehypePlugins: [typeof rehypeKatex, Record<string, unknown>][] = [
  [rehypeKatex, { trust: false, throwOnError: false, errorColor: 'var(--err)', maxSize: 10, maxExpand: 1000 }],
];

function textOf(n: ReactNode): string {
  if (typeof n === 'string') return n;
  if (Array.isArray(n)) return n.map(textOf).join('');
  return '';
}

function Pre({ children }: { children?: ReactNode }) {
  const child = children as ReactElement<{ className?: string; children?: ReactNode }> | undefined;
  const lang = /language-([\w+-]+)/.exec(child?.props?.className ?? '')?.[1] ?? '';
  return <CodeBlock lang={lang} code={textOf(child?.props?.children).replace(/\n$/, '')} />;
}

const components: Components = {
  a: MarkdownLink,
  img: MarkdownImage,
  pre: Pre,
};

/** A streaming answer can end inside `$$`; close it so the partial formula shows as KaTeX's error span. */
function closeOpenMath(text: string): string {
  if ((text.split('$$').length - 1) % 2 === 0) return text;
  const after = text.slice(text.lastIndexOf('$$') + 2);
  return after.startsWith('\n') || after === '' ? `${text}\n$$` : `${text}$$`;
}

function MarkdownBody({ text }: { text: string }) {
  return (
    <div className={styles.md}>
      <ReactMarkdown remarkPlugins={remarkPlugins} rehypePlugins={rehypePlugins} components={components}>
        {closeOpenMath(text)}
      </ReactMarkdown>
    </div>
  );
}

export const Markdown = memo(MarkdownBody);
