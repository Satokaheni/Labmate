/** An opening fence: its marker character, its length, and its info string (the language, say). */
export interface Fence {
  char: string;
  len: number;
  info: string;
}

/** A line that opens a fence, or null. A backtick fence's info string may not hold a backtick, so
 *  "```code``` rest" is a line of text, not a fence. */
export function fenceOpen(line: string): Fence | null {
  const m = /^\s*(`{3,}|~{3,})(.*)$/.exec(line.replace(/\r?\n$/, ''));
  if (!m) return null;
  if (m[1][0] === '`' && m[2].includes('`')) return null;
  return { char: m[1][0], len: m[1].length, info: m[2].trim() };
}

/** Whether a line closes `open`: the same marker, at least as long, and nothing else on the line. */
export function fenceCloses(line: string, open: Fence): boolean {
  const m = /^\s*(`{3,}|~{3,})[ \t]*$/.exec(line.replace(/\r?\n$/, ''));
  return m !== null && m[1][0] === open.char && m[1].length >= open.len;
}

/** What may come before a mark and still leave it at the start of its line: quote and list markers. */
const LINE_LEAD = /^(?:\s*>)*\s*(?:(?:[-+*]|\d+[.)])\s+)*/;

const LIST_ITEM = /^\s{0,3}(?:[-+*]|\d+[.)])\s/;
/** A line that is only the start of an item so far: a bullet, or a number with or without its dot. */
const LIST_STUB = /^\s{0,3}(?:[-+*]|\d{1,9}[.)]?)\s*$/;

/** Split markdown at blank lines that sit outside fenced code and `$$` blocks.
 *  Invariant: done.join('') + tail === md. A block is only closed once the next
 *  non-blank line arrives, so a done block never changes afterwards. */
export function splitBlocks(md: string): { done: string[]; tail: string } {
  const lines = md.match(/[^\n]*\n|[^\n]+$/g) ?? [];
  const done: string[] = [];
  let cur = '';
  let fence: Fence | null = null;
  let inMath = false;
  let pendingBlank = false;
  // The block has a list item outside fences, wherever in the block it starts.
  let hasList = false;
  for (const line of lines) {
    const blank = line.trim() === '';
    if (blank && !fence && !inMath) {
      cur += line;
      pendingBlank = true;
      continue;
    }
    // A list is one block, as it is when the whole text is parsed: after a blank line, an indented line,
    // the next item, or the first characters of one still belong to it.
    if (pendingBlank && hasList && (/^[ \t]{2,}\S/.test(line) || LIST_ITEM.test(line) || LIST_STUB.test(line))) pendingBlank = false;
    if (pendingBlank) {
      done.push(cur);
      cur = '';
      pendingBlank = false;
      hasList = false;
    }
    if (fence) {
      if (fenceCloses(line, fence)) fence = null;
    } else {
      const open = fenceOpen(line);
      if (open) fence = open;
      else {
        if (LIST_ITEM.test(line) && !inMath) hasList = true;
        // Dollars in inline code are code, not the start of a formula; and a block only starts at the
        // start of a line.
        const t = line.replace(/`[^`]*`/g, '');
        const n = t.split('$$').length - 1;
        const starts = t.slice(LINE_LEAD.exec(t)?.[0].length ?? 0).startsWith('$$');
        if (n % 2 === 1 && (inMath || starts)) inMath = !inMath;
      }
    }
    cur += line;
  }
  return { done, tail: cur };
}

/** The lines of a text, each with its line ending, and the offset each starts at. */
function linesOf(text: string): { line: string; offset: number }[] {
  const out: { line: string; offset: number }[] = [];
  let offset = 0;
  for (const line of text.match(/[^\n]*\n|[^\n]+$/g) ?? []) {
    out.push({ line, offset });
    offset += line.length;
  }
  return out;
}

/**
 * A fence still open at the end of the text: where its line starts, the text before it, its language
 * and the code so far. Null when every fence in the text is closed.
 */
export function openFence(text: string): { start: number; before: string; lang: string; code: string } | null {
  let open: Fence | null = null;
  let start = -1;
  let codeStart = 0;
  for (const { line, offset } of linesOf(text)) {
    if (open) {
      if (fenceCloses(line, open)) {
        open = null;
        start = -1;
      }
    } else {
      const found = fenceOpen(line);
      if (found) {
        open = found;
        start = offset;
        codeStart = offset + line.length;
      }
    }
  }
  if (!open || start < 0) return null;
  return {
    start,
    before: text.slice(0, start),
    lang: open.info.split(/\s+/)[0] ?? '',
    code: text.slice(codeStart).replace(/\n$/, ''),
  };
}

/**
 * A display formula still open at the end of the text (`$$` or `\[` with no closing mark yet), as the
 * text before it, its source so far, and what follows an open `\[` once a blank line or a list item
 * ends it. Fenced code and inline code are not maths.
 */
export function openMath(text: string): { before: string; source: string; after: string } | null {
  let fence: Fence | null = null;
  let start = -1;
  let cut = -1;
  let kind = '';
  for (const { line, offset } of linesOf(text)) {
    const bare = line.replace(/\r?\n$/, '');
    if (fence) {
      if (fenceCloses(bare, fence)) fence = null;
      continue;
    }
    const open = fenceOpen(bare);
    if (open) {
      fence = open;
      continue;
    }
    const t = bare.replace(/`[^`]*`/g, '');
    if (start < 0) {
      cut = -1;
      // Only a mark that starts the line opens a formula (after a list or quote marker at most).
      const rest = t.slice(LINE_LEAD.exec(t)?.[0].length ?? 0);
      if (rest.startsWith('\\[') && !rest.includes('\\]', 2)) {
        start = offset;
        kind = '\\[';
      } else if (rest.startsWith('$$') && (rest.split('$$').length - 1) % 2 === 1) {
        start = offset;
        kind = '$$';
      }
    } else if ((kind === '\\[' && t.includes('\\]')) || (kind === '$$' && (t.split('$$').length - 1) % 2 === 1)) {
      start = -1;
      cut = -1;
    } else if (cut < 0 && kind === '\\[' && (bare.trim() === '' || LIST_ITEM.test(bare))) {
      // A `\[` holds no blank line, and a list item is more likely a list than part of a formula: if
      // no closing mark follows, the source ends here, and what follows is drawn as it is.
      cut = offset;
    }
  }
  if (start < 0) return null;
  if (cut >= 0) return { before: text.slice(0, start), source: text.slice(start, cut), after: text.slice(cut) };
  return { before: text.slice(0, start), source: text.slice(start), after: '' };
}

/**
 * The text of a streamed block without a last line that is only the start of a rule, a heading or a
 * table: `-` under a line makes it a heading, so it is held back until more text arrives.
 */
export function holdBack(text: string): string {
  const i = text.lastIndexOf('\n');
  const last = text.slice(i + 1);
  if (/^\s{0,3}[-=#*_|]{1,3}\s*$/.test(last) && last.trim() !== '') return i < 0 ? '' : text.slice(0, i + 1);
  return text;
}
