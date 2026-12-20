// Draws characters a reader cannot see as marks, so the approval card shows the command that will
// run. The classes are Unicode's: control, format, the line and paragraph separators, the default
// ignorable characters (tags, variation selectors, joiners, fillers), every space but the plain
// one, and the Braille blank. Tab and line feed are left as they are, as are letters and emoji.
const HIDDEN = new RegExp(
  [
    '[\\p{Cc}--[\\t\\n]]',
    '\\p{Cf}',
    '\\p{Zl}',
    '\\p{Zp}',
    '\\p{Default_Ignorable_Code_Point}',
    '[\\p{Zs}--[ ]]',
    '\\u2800',
  ].join('|'),
  'gv',
);

export function visibleText(s: string): { text: string; changed: boolean } {
  let changed = false;
  const text = s.replace(HIDDEN, (ch) => {
    changed = true;
    return `⟨U+${ch.codePointAt(0)!.toString(16).toUpperCase().padStart(4, '0')}⟩`;
  });
  return { text, changed };
}
