// The tree half of the maths syntax in mathSyntax.ts: the parser's tokens become the same `math` and
// `inlineMath` nodes remark-math makes, so rehype-katex draws them alike.
import { FLOW, mathSyntax, NEWLINE, TEXT, VALUE } from './mathSyntax';

interface MathNode {
  type: 'math' | 'inlineMath';
  value: string;
  data: unknown;
}
interface Token {
  type: string;
}
interface CompileContext {
  stack: unknown[];
  enter(node: MathNode, token: Token): void;
  exit(token: Token): void;
  sliceSerialize(token: Token): string;
}

function node(display: boolean): MathNode {
  return display
    ? { type: 'math', value: '', data: { hName: 'pre', hChildren: [] } }
    : { type: 'inlineMath', value: '', data: { hName: 'code', hProperties: { className: ['language-math', 'math-inline'] }, hChildren: [] } };
}

/** Sets what the renderer draws, the way remark-math does: a `code.math-display` in a `pre`, or a `code.math-inline`. */
function finish(n: MathNode): void {
  const value = n.value.trim();
  n.value = value;
  const text = { type: 'text', value };
  const data = n.data as { hChildren: unknown[] };
  data.hChildren = n.type === 'math' ? [{ type: 'element', tagName: 'code', properties: { className: ['language-math', 'math-display'] }, children: [text] }] : [text];
}

const top = (c: CompileContext) => c.stack[c.stack.length - 1] as MathNode;

const fromMarkdown = {
  enter: {
    [TEXT](this: CompileContext, token: Token) {
      this.enter(node(false), token);
    },
    [FLOW](this: CompileContext, token: Token) {
      this.enter(node(true), token);
    },
  },
  exit: {
    [VALUE](this: CompileContext, token: Token) {
      top(this).value += this.sliceSerialize(token);
    },
    [NEWLINE](this: CompileContext) {
      top(this).value += '\n';
    },
    [TEXT](this: CompileContext, token: Token) {
      finish(top(this));
      this.exit(token);
    },
    [FLOW](this: CompileContext, token: Token) {
      finish(top(this));
      this.exit(token);
    },
  },
};

/** remark plugin: add it after remark-math (with `singleDollarTextMath: false`), so it is tried first. */
export function mathRules(this: { data(): object }) {
  const data = this.data() as Record<string, unknown[] | undefined>;
  (data.micromarkExtensions ??= []).push(mathSyntax);
  (data.fromMarkdownExtensions ??= []).push(fromMarkdown);
}
