// GitHub-flavoured markdown with maths. Raw HTML is shown as text (it is not parsed), links go
// through the engine, images are never loaded, and a fenced block is a CodeBlock.
import { memo, type ReactElement, type ReactNode } from 'react';
import ReactMarkdown, { type Components } from 'react-markdown';
import remarkGfm from 'remark-gfm';
import remarkMath from 'remark-math';
import rehypeKatex from 'rehype-katex';
import 'katex/dist/katex.min.css';
import { CodeBlock } from './CodeBlock';
import { mathRules, unfinishedLinks } from './remarkMaths';
import { MarkdownImage, MarkdownLink } from './MarkdownLink';
import styles from './Markdown.module.css';

const remarkPlugins = [remarkGfm, remarkMath, mathRules];
// The block still arriving: a bare address at its end is not a link yet.
const unfinishedPlugins = [remarkGfm, remarkMath, mathRules, unfinishedLinks];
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

function MarkdownBody({ text, unfinished = false }: { text: string; unfinished?: boolean }) {
  return (
    <div className={styles.md}>
      <ReactMarkdown
        remarkPlugins={unfinished ? unfinishedPlugins : remarkPlugins}
        rehypePlugins={rehypePlugins}
        components={components}
      >
        {text}
      </ReactMarkdown>
    </div>
  );
}

export const Markdown = memo(MarkdownBody);
