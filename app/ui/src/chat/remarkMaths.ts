// Maths rules for an answer, applied to the parsed tree and never to code. The parser reads `$`, `$$`
// and display blocks; these rules decide which of the model's text becomes a formula. Positions in the
// source let a rule see the characters as written (a backslash is gone from the text node's value).

/** The parts of a syntax node these rules read. */
interface Node {
  type: string;
  value?: string;
  data?: unknown;
  children?: Node[];
  position?: { start: { offset?: number }; end: { offset?: number } };
}

/** The markdown source the tree was parsed from. */
interface Source {
  value: unknown;
}

/** A pair of brackets is maths only when its content looks like it: LaTeX, `=`, `^`, `_` or braces. */
export function looksLikeMath(s: string): boolean {
  return /[\\=^_{}]/.test(s);
}

/** A display formula, drawn the way remark-math draws its own: a `pre` holding `code.math-display`. */
export function displayNode(value: string): Node {
  const code = { type: 'element', tagName: 'code', properties: { className: ['language-math', 'math-display'] }, children: [{ type: 'text', value }] };
  return { type: 'math', value, data: { hName: 'pre', hChildren: [code] } };
}

/** An inline formula, drawn the way remark-math draws its own: a `code.math-inline`. */
export function inlineNode(value: string): Node {
  return { type: 'inlineMath', value, data: { hName: 'code', hProperties: { className: ['language-math', 'math-inline'] }, hChildren: [{ type: 'text', value }] } };
}

const SPACE = /\s/;
const DIGIT = /\d/;

/** The source text of a node, or '' when the node has no position. */
function rawOf(node: Node, src: string): string {
  const start = node.position?.start.offset;
  const end = node.position?.end.offset;
  return start === undefined || end === undefined ? '' : src.slice(start, end);
}

/**
 * Pandoc's rule for one `$`: the opening dollar has no space after it; the closing dollar has no space
 * before it and no digit after it. A `$…$` that fails it stays as the model wrote it.
 */
function singleDollarOpens(raw: string, src: string, end: number): boolean {
  if (raw.length < 3 || raw[1] === '$') return true; // `$$` is not this rule
  const closeAt = raw.length - 1;
  if (SPACE.test(raw[1]) || SPACE.test(raw[closeAt - 1])) return false;
  const after = src[end] ?? '';
  return !DIGIT.test(after);
}

/** A paragraph that is one `\[…\]` pair, or one `$$…$$`, becomes a display formula. */
function paragraphAsDisplay(p: Node, src: string): Node | null {
  const raw = rawOf(p, src).trim();
  const pair = /^\\\[([\s\S]+)\\\]$/.exec(raw);
  if (pair && looksLikeMath(pair[1])) return displayNode(pair[1].trim());
  const kids = (p.children ?? []).filter((c) => !(c.type === 'text' && (c.value ?? '').trim() === ''));
  if (kids.length === 1 && kids[0].type === 'inlineMath' && rawOf(kids[0], src).startsWith('$$')) {
    return displayNode(kids[0].value ?? '');
  }
  return null;
}

/** Inside one text node, a `\(…\)` or `\[…\]` pair that looks like maths becomes an inline formula. */
function pairsInText(node: Node, src: string): Node[] {
  const raw = rawOf(node, src);
  if (!raw.includes('\\(') && !raw.includes('\\[')) return [node];
  const out: Node[] = [];
  const pair = /\\\(([\s\S]+?)\\\)|\\\[([\s\S]+?)\\\]/g;
  let last = 0;
  let m: RegExpExecArray | null;
  while ((m = pair.exec(raw)) !== null) {
    const inner = m[1] ?? m[2] ?? '';
    if (!looksLikeMath(inner)) continue;
    if (m.index > last) out.push({ type: 'text', value: raw.slice(last, m.index) });
    out.push(inlineNode(inner.trim()));
    last = m.index + m[0].length;
  }
  if (out.length === 0) return [node];
  if (last < raw.length) out.push({ type: 'text', value: raw.slice(last) });
  return out;
}

/** Walks the tree, replacing nodes in place: paragraphs first, then the inline rules. */
function walk(node: Node, src: string, rule: (child: Node, src: string) => Node[]): void {
  if (!node.children) return;
  node.children = node.children.flatMap((child) => rule(child, src));
  for (const c of node.children) walk(c, src, rule);
}

/** remark plugin: `$`, `$$`, `\[…\]` and `\(…\)` rules for a finished or streamed answer. */
export function mathRules() {
  return (tree: Node, file: Source) => {
    const src = String(file.value ?? '');
    walk(tree, src, (child, s) => {
      if (child.type === 'paragraph') {
        const display = paragraphAsDisplay(child, s);
        if (display) return [display];
      }
      if (child.type === 'inlineMath') {
        const raw = rawOf(child, s);
        const end = child.position?.end.offset ?? 0;
        if (!singleDollarOpens(raw, s, end)) return [{ type: 'text', value: raw }];
      }
      if (child.type === 'text') return pairsInText(child, s);
      return [child];
    });
  };
}

/**
 * remark plugin for the block still arriving: a link whose address runs to the end of the text stays
 * plain text until something follows it, since the address may still grow.
 */
export function unfinishedLinks() {
  return (tree: Node, file: Source) => {
    const src = String(file.value ?? '');
    const end = src.trimEnd().length;
    walk(tree, src, (child, s) => {
      if (child.type !== 'link') return [child];
      const raw = rawOf(child, s);
      const at = child.position?.end.offset ?? 0;
      if (at < end || raw.startsWith('[') || raw.startsWith('<')) return [child];
      return [{ type: 'text', value: raw }];
    });
  };
}
