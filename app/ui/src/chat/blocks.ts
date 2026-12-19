/** Split markdown at blank lines that sit outside fenced code and `$$` blocks.
 *  Invariant: done.join('') + tail === md. A block is only closed once the next
 *  non-blank line arrives, so a done block never changes afterwards. */
export function splitBlocks(md: string): { done: string[]; tail: string } {
  const lines = md.match(/[^\n]*\n|[^\n]+$/g) ?? [];
  const done: string[] = [];
  let cur = '';
  let fence = '';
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
    const marker = fenceMarker(line);
    if (marker) {
      if (!fence) fence = marker;
      else if (marker === fence) fence = '';
    } else if (!fence) {
      // Dollars in inline code are code, not the start of a formula.
      const n = line.replace(/`[^`]*`/g, '').split('$$').length - 1;
      if (n % 2 === 1) inMath = !inMath;
    }
    cur += line;
  }
  return { done, tail: cur };
}

/** A line that opens or closes a fence: its marker, ``` or ~~~, else ''. */
function fenceMarker(line: string): string {
  return /^\s*(```|~~~)/.exec(line)?.[1] ?? '';
}

/**
 * A fence still open at the end of the text, as the text before it, its language and the code so
 * far. Null when every fence in the text is closed.
 */
export function openFence(text: string): { before: string; lang: string; code: string } | null {
  const lines = text.match(/[^\n]*\n|[^\n]+$/g) ?? [];
  let offset = 0;
  let start = -1;
  let marker = '';
  let lang = '';
  let codeStart = 0;
  for (const line of lines) {
    const m = /^\s*(```|~~~)(.*)$/.exec(line.replace(/\n$/, ''));
    if (m) {
      if (start < 0) {
        start = offset;
        marker = m[1];
        lang = m[2].trim().split(/\s+/)[0] ?? '';
        codeStart = offset + line.length;
      } else if (m[1] === marker && m[2].trim() === '') {
        start = -1;
      }
    }
    offset += line.length;
  }
  if (start < 0) return null;
  return { before: text.slice(0, start), lang, code: text.slice(codeStart).replace(/\n$/, '') };
}
