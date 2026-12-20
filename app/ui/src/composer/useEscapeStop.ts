// Esc twice stops a live run wherever focus is in the window. A key held down is one press; Esc
// that closes a menu, the drawer or the picker is not counted.
import { useEffect, useRef } from 'react';
import type { Store } from '../state/store';
import { escapeKey } from './keys';

/** Whether a menu or the picker is open: an Esc then closes it, and does not count toward a stop. */
function menuIsOpen(): boolean {
  if (document.querySelector('dialog[open], .frame[data-drawer="open"]')) return true;
  return Array.from(document.querySelectorAll('[popover]')).some((el) => {
    try {
      return el.matches(':popover-open');
    } catch {
      return false;
    }
  });
}

export function useEscapeStop(running: boolean, store: Store) {
  const escAt = useRef<number | null>(null);
  const live = useRef({ running, store });
  useEffect(() => {
    live.current = { running, store };
  });
  useEffect(() => {
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (e.key !== 'Escape' || e.repeat || e.isComposing || e.keyCode === 229 || e.defaultPrevented) return;
      if (!live.current.running || menuIsOpen()) return;
      const step = escapeKey(escAt.current, Date.now());
      escAt.current = step.at;
      if (step.stop) void live.current.store.stop();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);
}
