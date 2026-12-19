// The box's text. It is uncontrolled: typing never redraws the view. The store's draft is shown
// when it changes (a chat switch, a failed send given back), and what is typed is written to the
// store on blur, before an approval card hides the box, and before a folder change.
import { useLayoutEffect, useRef, useState, useEffect } from 'react';
import type { Store } from '../state/store';

/** Grows the box to fit its text; CSS caps it at 14 lines. */
export function grow(el: HTMLTextAreaElement) {
  el.style.height = 'auto';
  el.style.height = `${el.scrollHeight}px`;
}

export interface Draft {
  textRef: React.RefObject<HTMLTextAreaElement | null>;
  hasText: boolean;
  /** Writes the box's text to the store, if it differs from what the store has. */
  flush: () => void;
  /** Empties the box, and its record of the store's draft. */
  clear: () => void;
  /** Puts `text` in the box (recall, a picked file) and records that it is typed. */
  setText: (text: string) => void;
  /** Call after a change the box made itself (typing, a pick). */
  changed: () => void;
}

export function useDraft(key: string, draft: string, store: Store): Draft {
  const textRef = useRef<HTMLTextAreaElement>(null);
  const synced = useRef({ key: '', draft: '' });
  const [hasText, setHasText] = useState(false);

  const flush = () => {
    const el = textRef.current;
    if (!el || el.value === synced.current.draft) return;
    synced.current = { key, draft: el.value };
    store.setDraft(el.value);
  };

  // A new chat shows its own draft. The same chat's draft changing (a failed send given back) puts
  // it in front of what is typed since the last write, so nothing typed is lost.
  useLayoutEffect(() => {
    const el = textRef.current;
    if (!el) return;
    const prev = synced.current;
    if (prev.key !== key) {
      el.value = draft;
    } else if (draft !== prev.draft && el.value !== draft) {
      const typed = el.value;
      el.value = typed.trim() === '' || typed === prev.draft ? draft : `${draft}\n\n${typed}`;
    }
    synced.current = { key, draft };
    grow(el);
    setHasText(el.value.trim() !== '');
  }, [key, draft]);

  // A narrower window wraps the text onto more lines: measure the box again.
  useEffect(() => {
    const onResize = () => {
      if (textRef.current) grow(textRef.current);
    };
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, []);

  const clear = () => {
    const el = textRef.current;
    if (el) {
      el.value = '';
      grow(el);
    }
    synced.current = { key, draft: '' };
    setHasText(false);
  };

  const setText = (text: string) => {
    const el = textRef.current;
    if (!el) return;
    el.value = text;
    grow(el);
    setHasText(text.trim() !== '');
  };

  const changed = () => {
    const el = textRef.current;
    if (!el) return;
    grow(el);
    setHasText(el.value.trim() !== '');
  };

  return { textRef, hasText, flush, clear, setText, changed };
}
