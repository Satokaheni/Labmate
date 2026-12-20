// Two small decisions the maths constructs share: what `\[…\]` holds, and which scans are known to fail.

/**
 * Whether the inside of `\[…\]` is text, not maths (R66). It is maths when it holds a LaTeX command (a
 * backslash and letters). Without one, it is maths when it has an operator (`=`, `^`, `_`, `<`, `>`,
 * `+`) and fewer than two ordinary words (three letters or more), not counting what sits in `_{…}` or
 * `^{…}` or follows a `_` or `^`. So `\[1, 2\]`, `\[x\]` and `\[TODO: rename user_id\]` are text.
 */
export function isProse(inside: string): boolean {
  if (/\\[A-Za-z]/.test(inside)) return false;
  // One token with no space, `=` or `^` is a name (`user_id`, `x86_64`, `C++`, `<name>`), not a formula.
  if (!/[\s=^]/.test(inside.trim())) return true;
  if (!/[=^_<>+]/.test(inside)) return true;
  const words = inside.replace(/[_^]\{[^{}]*\}/g, ' ').replace(/[_^][A-Za-z]+/g, ' ').match(/[A-Za-z]{3,}/g) ?? [];
  return words.length >= 2;
}

/**
 * Constructs whose scan reached the end of the text of one parser context without finding a closing
 * mark. No later mark of the same kind there can close either, so it gives up at once: otherwise every
 * unclosed `\(` or `\[` would read to the end again, and the cost grows with the square of the text.
 */
const exhausted = new WeakMap<object, Set<string>>();
export const isExhausted = (ctx: object, name: string) => exhausted.get(ctx)?.has(name) === true;
export function setExhausted(ctx: object, name: string): void {
  const names = exhausted.get(ctx) ?? new Set<string>();
  names.add(name);
  exhausted.set(ctx, names);
}

/**
 * A finished text whose line opens `\[` with no `\]` anywhere after it: the opener is written as a plain bracket, so the
 * lines below it (a list, a quote) are read as what they are and not swallowed into a formula that never
 * closes. Fenced code is left alone.
 */
export function guardUnclosed(text: string): string {
  if (!text.includes('\\[')) return text;
  const lines = text.split('\n');
  let fence = false;
  const starts: number[] = [];
  const closes: number[] = [];
  lines.forEach((line, i) => {
    if (/^\s{0,3}(```|~~~)/.test(line)) fence = !fence;
    else if (!fence) {
      if (/^\s{0,3}(>\s?)*\\\[/.test(line)) starts.push(i);
      if (line.includes('\\]')) closes.push(i);
    }
  });
  const last = closes.length > 0 ? closes[closes.length - 1] : -1;
  for (const i of starts) {
    if (i > last || (i === last && !lines[i].includes('\\]'))) lines[i] = lines[i].replace(/\\\[/, '&#91;');
  }
  return lines.join('\n');
}
