// A menu is a native popover: the browser draws it on top, closes it on Esc and on an outside
// click, and the menu says so with a toggle. Arrow keys move between its items.
import { useLayoutEffect, useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';
import { moveFocus } from './menuFocus';
import styles from './composer.module.css';

interface MenuProps {
  /** The element the menu opens beside. Its place is read when the menu opens. */
  anchor: HTMLElement | null;
  label: string;
  role?: 'menu' | 'listbox';
  /** Puts focus on the first item when the menu opens. */
  focusFirst?: boolean;
  /** Called when the browser closes the menu itself (Esc, an outside click). */
  onClose: () => void;
  children: ReactNode;
}

/** Above the anchor, its right edge lined up with the anchor's. Read once, so the menu does not follow a moving card. */
function placeAbove(anchor: HTMLElement | null): { right: number; bottom: number } {
  if (!anchor) return { right: 8, bottom: 8 };
  const r = anchor.getBoundingClientRect();
  return { right: Math.max(8, window.innerWidth - r.right), bottom: window.innerHeight - r.top + 6 };
}

export function Menu({ anchor, label, role = 'menu', focusFirst = true, onClose, children }: MenuProps) {
  const ref = useRef<HTMLDivElement>(null);
  const [placed] = useState(() => placeAbove(anchor));
  const close = useRef(onClose);
  useEffect(() => {
    close.current = onClose;
  });

  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    // jsdom has no popover; the menu is then simply in the page.
    if (typeof el.showPopover === 'function') el.showPopover();
    if (focusFirst) moveFocus(el, 'Home');
    return () => {
      if (typeof el.hidePopover === 'function' && el.matches(':popover-open')) el.hidePopover();
    };
  }, [focusFirst]);

  // The browser's own close (Esc, an outside click) reaches us as a toggle to "closed".
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const onToggle = (e: Event) => {
      if ((e as Event & { newState?: string }).newState === 'closed') close.current();
    };
    el.addEventListener('toggle', onToggle);
    return () => el.removeEventListener('toggle', onToggle);
  }, []);

  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key === 'Escape') {
      // Esc that closes a menu is not a press of Esc for the run; the box never hears it.
      e.stopPropagation();
      e.preventDefault();
      close.current();
      return;
    }
    if (ref.current && moveFocus(ref.current, e.key)) e.preventDefault();
  };

  return (
    <div
      ref={ref}
      popover="auto"
      role={role}
      aria-label={label}
      className={styles.menu}
      style={placed}
      onKeyDown={onKeyDown}
    >
      {children}
    </div>
  );
}
