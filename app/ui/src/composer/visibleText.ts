// Draws invisible and direction-changing characters as marks, so the approval card shows the
// command that will run, not one a right-to-left override or a zero-width space makes it look like.
const HIDDEN = /[\u0000-\u0008\u000B\u000C\u000E-\u001F\u007F-\u009F\u00AD\u061C\u180E\u200B-\u200F\u202A-\u202E\u2060-\u206F\uFEFF\uFFF9-\uFFFB]/g;

export function visibleText(s: string): { text: string; changed: boolean } {
  let changed = false;
  const text = s.replace(HIDDEN, (ch) => {
    changed = true;
    return `⟨U+${ch.codePointAt(0)!.toString(16).toUpperCase().padStart(4, '0')}⟩`;
  });
  return { text, changed };
}
