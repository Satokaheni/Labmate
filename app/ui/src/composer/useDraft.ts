// The box's text is the store's draft. Typing writes it to the store at once, and the box shows
// what the store has when it changes from outside (a chat switch, a send given back). Nothing is
// kept in two places, so a chat switch with text in the box loses nothing and needs no blur.
import { useLayoutEffect, useRef, useEffect } from 'react';
import type { Store } from '../state/store';

/** Grows the box to fit its text; CSS caps it. */
export function grow(el: HTMLTextAreaElement) {
  el.style.height = 'auto';
  el.style.height = `${el.scrollHeight}px`;
}

export interface Draft {
  textRef: React.RefObject<HTMLTextAreaElement | null>;
  /** Whether the draft has anything but spaces. */
  hasText: boolean;
  /** Writes what is in the box to the store. Call after every change the box made. */
  commit: () => void;
  /** Puts `text` in the box and in the store (recall, a picked file, a mention). */
  setText: (text: string) => void;
}

/**
 * `key` names the chat or fresh chat on screen; `draft` is the store's draft for it. A new key puts
 * that chat's draft in the box; the same key with a changed draft puts the new draft in the box
 * (a send given back, or a send that took its text).
 */
export function useDraft(key: string, draft: string, store: Store): Draft {
  const textRef = useRef<HTMLTextAreaElement>(null);

  useLayoutEffect(() => {
    const el = textRef.current;
    if (!el) return;
    if (el.value !== draft) el.value = draft;
    grow(el);
  }, [key, draft]);

  // A narrower window wraps the text onto more lines: measure the box again.
  useEffect(() => {
    const onResize = () => {
      if (textRef.current) grow(textRef.current);
    };
    window.addEventListener('resize', onResize);
    // The box's own width changes when the sidebar is dragged, and goes from none to all of it when the approval card goes.
    const el = textRef.current;
    let width = -1;
    const observer = typeof ResizeObserver === 'function' ? new ResizeObserver(() => {
      if (!el || el.clientWidth === width) return;
      width = el.clientWidth;
      if (width > 0) grow(el);
    }) : undefined;
    if (el) observer?.observe(el);
    return () => {
      window.removeEventListener('resize', onResize);
      observer?.disconnect();
    };
  }, []);

  const commit = () => {
    const el = textRef.current;
    if (!el) return;
    store.setDraft(el.value);
    grow(el);
  };

  const setText = (text: string) => {
    const el = textRef.current;
    if (!el) return;
    el.value = text;
    store.setDraft(text);
    grow(el);
  };

  return { textRef, hasText: draft.trim() !== '', commit, setText };
}
