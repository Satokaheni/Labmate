// Maths written as a whole line, or between \[ and \], is drawn as a display formula. remark-math
// reads `$$` on lines of their own as display maths; a one-line `$$…$$` would sit at the left as
// inline maths, and \[ \] is not read at all. Fenced code is left as it is.
export function displayMaths(text: string): string {
  const out: string[] = [];
  let fence = '';
  for (const line of text.split('\n')) {
    const marker = /^\s*(```|~~~)/.exec(line)?.[1] ?? '';
    if (marker) {
      if (!fence) fence = marker;
      else if (marker === fence) fence = '';
      out.push(line);
      continue;
    }
    if (fence) {
      out.push(line);
      continue;
    }
    const t = line.trim();
    const one = /^\$\$(.+)\$\$$/.exec(t) ?? /^\\\[(.*)\\\]$/.exec(t);
    if (one) out.push('$$', one[1].trim(), '$$');
    else if (t === '\\[' || t === '\\]') out.push('$$');
    else out.push(line);
  }
  return out.join('\n');
}
