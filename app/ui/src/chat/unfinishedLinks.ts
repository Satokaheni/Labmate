// For the block still arriving: a link whose address runs to the end of the text stays plain text
// until something follows it, since the address may still grow.

interface Node {
  type: string;
  value?: string;
  children?: Node[];
  position?: { start: { offset?: number }; end: { offset?: number } };
}

function rewrite(node: Node, src: string, end: number): void {
  if (!node.children) return;
  node.children = node.children.map((child) => {
    if (child.type !== 'link') return child;
    const at = child.position?.end.offset ?? 0;
    const from = child.position?.start.offset ?? 0;
    const raw = src.slice(from, at);
    if (at < end || raw.startsWith('[') || raw.startsWith('<')) return child;
    return { type: 'text', value: raw };
  });
  for (const c of node.children) rewrite(c, src, end);
}

/** remark plugin. */
export function unfinishedLinks() {
  return (tree: Node, file: { value: unknown }) => {
    const src = String(file.value ?? '');
    rewrite(tree, src, src.trimEnd().length);
  };
}
