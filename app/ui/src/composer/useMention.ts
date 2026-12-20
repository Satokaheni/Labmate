// The "@" file picker's state: opened by typing an "@" or by "Mention a file", it inserts the chosen
// path where the "@" word is, and leaves the text alone when the caret has moved away from it.
import { useCallback, useState } from 'react';
import type { Api } from '../api/types';
import type { Draft } from './useDraft';

/** The file picker, open from an "@" typed in the box, from `start` to the caret. */
export interface Picker {
  query: string;
  start: number;
}

export function useMention(draft: Draft, api: Api, workspace: string) {
  const [picker, setPicker] = useState<Picker | null>(null);

  const pick = (path: string) => {
    const el = draft.textRef.current;
    if (!el || !picker) return;
    const caret = el.selectionStart;
    // The caret moved before the "@": the word is no longer the one the picker was opened for.
    if (caret <= picker.start || el.value[picker.start] !== '@') {
      setPicker(null);
      return;
    }
    const token = /\s/.test(path) ? `"${path}"` : path;
    const insert = `@${token} `;
    el.value = el.value.slice(0, picker.start) + insert + el.value.slice(caret);
    const at = picker.start + insert.length;
    el.setSelectionRange(at, at);
    draft.commit();
    setPicker(null);
    el.focus();
  };

  // "Mention a file" puts an "@" at the caret and opens the same picker as typing one.
  const mention = () => {
    const el = draft.textRef.current;
    if (!el) return;
    const at = el.selectionStart;
    // A space comes first, unless the caret is at the start or after a space: "in@file" is not a mention.
    const before = el.value.slice(0, at);
    const lead = before === '' || /\s$/.test(before) ? '' : ' ';
    el.setRangeText(`${lead}@`, at, at, 'end');
    draft.commit();
    setPicker({ query: '', start: at + lead.length });
    el.focus();
  };

  const onInput = () => {
    const el = draft.textRef.current;
    if (!el) return;
    draft.commit();
    const caret = el.selectionStart;
    const m = /(^|\s)@([^\s@]*)$/.exec(el.value.slice(0, caret));
    if (m) setPicker({ query: m[2], start: caret - m[2].length - 1 });
    else if (picker) setPicker(null);
  };

  const search = useCallback((query: string) => api.searchFiles(workspace, query), [api, workspace]);
  const closePicker = useCallback(() => setPicker(null), []);
  return { picker, closePicker, pick, mention, onInput, search };
}
