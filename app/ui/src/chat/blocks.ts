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
  for (const line of lines) {
    const blank = line.trim() === '';
    if (blank && !fence && !inMath) {
      cur += line;
      pendingBlank = true;
      continue;
    }
    if (pendingBlank) {
      done.push(cur);
      cur = '';
      pendingBlank = false;
    }
    if (fence) {
      if (fenceCloses(line, fence)) fence = null;
    } else {
      const open = fenceOpen(line);
      if (open) fence = open;
      else {
        // Dollars in inline code are code, not the start of a formula.
        const n = line.replace(/`[^`]*`/g, '').split('$$').length - 1;
        if (n % 2 === 1) inMath = !inMath;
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
 * A fence still open at the end of the text, as the text before it, its language and the code so
 * far. Null when every fence in the text is closed.
 */
export function openFence(text: string): { before: string; lang: string; code: string } | null {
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
    before: text.slice(0, start),
    lang: open.info.split(/\s+/)[0] ?? '',
    code: text.slice(codeStart).replace(/\n$/, ''),
  };
}

/**
 * A display formula still open at the end of the text (`$$` or `\[` with no closing mark yet), as the
 * text before it and its source so far. Fenced code and inline code are not maths.
 */
export function openMath(text: string): { before: string; source: string } | null {
  let fence: Fence | null = null;
  let start = -1;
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
      const bracket = t.indexOf('\\[');
      if (bracket >= 0 && !t.includes('\\]', bracket)) {
        start = offset;
        kind = '\\[';
      } else if ((t.split('$$').length - 1) % 2 === 1) {
        start = offset;
        kind = '$$';
      }
    } else if ((kind === '\\[' && t.includes('\\]')) || (kind === '$$' && (t.split('$$').length - 1) % 2 === 1)) {
      start = -1;
    }
  }
  if (start < 0) return null;
  return { before: text.slice(0, start), source: text.slice(start) };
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
