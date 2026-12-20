// GitHub-flavoured markdown with maths. Raw HTML is shown as text (it is not parsed), links go
// through the engine, images are never loaded, and a fenced block is a CodeBlock.
import { createContext, memo, useContext, type ReactElement, type ReactNode } from 'react';
import ReactMarkdown, { type Components, type Options } from 'react-markdown';
import remarkGfm from 'remark-gfm';
import remarkMath from 'remark-math';
import rehypeKatex from 'rehype-katex';
import 'katex/dist/katex.min.css';
import { CodeBlock } from './CodeBlock';
import { mathRules } from './remarkMaths';
import { unfinishedLinks } from './unfinishedLinks';
import { MarkdownImage, MarkdownLink } from './MarkdownLink';
import styles from './Markdown.module.css';

// remark-math keeps `$$`; single dollars are decided by mathRules, which must come after it.
type Plugins = NonNullable<Options['remarkPlugins']>;
const remarkPlugins: Plugins = [remarkGfm, [remarkMath, { singleDollarTextMath: false }], mathRules];
// The block still arriving: a bare address at its end is not a link yet.
const unfinishedPlugins: Plugins = [...remarkPlugins, unfinishedLinks];
// Maths from the answer can't load anything: no trust, and size and expansion are capped.
const rehypePlugins: [typeof rehypeKatex, Record<string, unknown>][] = [
  [rehypeKatex, { trust: false, throwOnError: false, errorColor: 'var(--err)', maxSize: 10, maxExpand: 1000 }],
];

function textOf(n: ReactNode): string {
  if (typeof n === 'string') return n;
  if (Array.isArray(n)) return n.map(textOf).join('');
  return '';
}

/** Where the fence still open at the end of the streamed text starts, or null: that block stays uncoloured. */
const OpenFenceAt = createContext<number | null>(null);

function Pre({ children, node }: { children?: ReactNode; node?: { position?: { start: { offset?: number } } } }) {
  const openAt = useContext(OpenFenceAt);
  const child = children as ReactElement<{ className?: string; children?: ReactNode }> | undefined;
  const lang = /language-([\w+-]+)/.exec(child?.props?.className ?? '')?.[1] ?? '';
  // The open fence is the last block, so any block that starts on or after its line is it.
  const open = openAt !== null && (node?.position?.start.offset ?? -1) >= openAt;
  return <CodeBlock lang={lang} code={textOf(child?.props?.children).replace(/\n$/, '')} plain={open} />;
}

const components: Components = {
  a: MarkdownLink,
  img: MarkdownImage,
  pre: Pre,
};

function MarkdownBody({ text, unfinished = false, openFenceAt = null }: { text: string; unfinished?: boolean; openFenceAt?: number | null }) {
  return (
    <div className={styles.md}>
      <OpenFenceAt value={openFenceAt}>
        <ReactMarkdown
          remarkPlugins={unfinished ? unfinishedPlugins : remarkPlugins}
          rehypePlugins={rehypePlugins}
          components={components}
        >
          {text}
        </ReactMarkdown>
      </OpenFenceAt>
    </div>
  );
}

export const Markdown = memo(MarkdownBody);
