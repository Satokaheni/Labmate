/** Split markdown at blank lines that sit outside fenced code and `$$` blocks.
 *  Invariant: done.join('') + tail === md. A block is only closed once the next
 *  non-blank line arrives, so a done block never changes afterwards. */
export function splitBlocks(md: string): { done: string[]; tail: string } {
  const lines = md.match(/[^\n]*\n|[^\n]+$/g) ?? [];
  const done: string[] = [];
  let cur = '';
  let inFence = false;
  let inMath = false;
  let pendingBlank = false;
  for (const line of lines) {
    const blank = line.trim() === '';
    if (blank && !inFence && !inMath) {
      cur += line;
      pendingBlank = true;
      continue;
    }
    if (pendingBlank) {
      done.push(cur);
      cur = '';
      pendingBlank = false;
    }
    if (line.trimStart().startsWith('```')) {
      inFence = !inFence;
    } else if (!inFence) {
      const n = line.split('$$').length - 1;
      if (n % 2 === 1) inMath = !inMath;
    }
    cur += line;
  }
  return { done, tail: cur };
}
