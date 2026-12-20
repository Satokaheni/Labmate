// A menu is a native popover: the browser draws it on top, closes it on Esc and on an outside
// click, and reports the close as a toggle. Arrow keys move between its items. Focus goes back to
// the box after every close except an outside click, which the user made on the page itself.
import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';
import { moveFocus } from './menuFocus';
import styles from './composer.module.css';

/**
 * Whether the last thing the user did on the page was a press outside every menu. A key press after
 * it (Esc, a letter) means the close was not an outside click.
 */
let pressedOutside = false;
if (typeof document !== 'undefined') {
  document.addEventListener('pointerdown', (e) => (pressedOutside = !(e.target instanceof Element && e.target.closest('[popover]'))), true);
  document.addEventListener('keydown', () => (pressedOutside = false), true);
}

/** Room kept between a menu and the window's edges. */
const EDGE = 8;

interface Place {
  /** Above the anchor: its distance from the window's bottom. Below it: its distance from the top. */
  bottom?: number;
  top?: number;
  maxHeight: number;
  left?: number;
  right?: number;
}

/** Below the anchor, inside the window: for an anchor at the top, where a menu above it would be off the window. */
function placeBelow(anchor: HTMLElement | null, align: 'left' | 'right'): Place {
  if (!anchor) return { top: EDGE, maxHeight: 240, right: EDGE };
  const r = anchor.getBoundingClientRect();
  const top = r.bottom + 6;
  const maxHeight = Math.max(96, window.innerHeight - top - EDGE);
  if (align === 'left') return { top, maxHeight, left: Math.max(EDGE, r.left) };
  return { top, maxHeight, right: Math.max(EDGE, window.innerWidth - r.right) };
}

/**
 * Above the anchor, inside the window. Lined up with the anchor's right edge, or its left edge
 * for `align: 'left'`. Its height is limited to the room above the anchor.
 */
function placeAbove(anchor: HTMLElement | null, align: 'left' | 'right'): Place {
  if (!anchor) return { bottom: EDGE, maxHeight: 240, right: EDGE };
  const r = anchor.getBoundingClientRect();
  const bottom = window.innerHeight - r.top + 6;
  const maxHeight = Math.max(96, r.top - 6 - EDGE);
  if (align === 'left') return { bottom, maxHeight, left: Math.max(EDGE, r.left) };
  return { bottom, maxHeight, right: Math.max(EDGE, window.innerWidth - r.right) };
}

interface MenuProps {
  /** The element the menu opens beside. Its place is read when the menu opens. */
  anchor: HTMLElement | null;
  label: string;
  role?: 'menu' | 'listbox';
  /** Puts focus on the first item when the menu opens. */
  focusFirst?: boolean;
  align?: 'left' | 'right';
  /** Above the anchor (the box's menus) or below it (the header's, which sits at the top of the window). */
  placement?: 'above' | 'below';
  /** Called when the menu closes, by Esc or by the browser. */
  onClose: () => void;
  /** Where focus goes after a close that was not an outside click. */
  returnFocus?: () => void;
  /** The most the menu may be tall, in pixels, however much room there is. */
  cap?: number;
  children: ReactNode;
}

export function Menu({ anchor, label, role = 'menu', focusFirst = true, align = 'right', placement = 'above', onClose, returnFocus, cap, children }: MenuProps) {
  const ref = useRef<HTMLDivElement>(null);
  const [placed] = useState(() => (placement === 'below' ? placeBelow(anchor, align) : placeAbove(anchor, align)));
  const callbacks = useRef({ onClose, returnFocus });
  useEffect(() => {
    callbacks.current = { onClose, returnFocus };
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
      if ((e as Event & { newState?: string }).newState !== 'closed') return;
      const outside = pressedOutside;
      pressedOutside = false;
      callbacks.current.onClose();
      if (!outside) callbacks.current.returnFocus?.();
    };
    el.addEventListener('toggle', onToggle);
    return () => el.removeEventListener('toggle', onToggle);
  }, []);

  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key === 'Escape') {
      // Esc that closes a menu is not a press of Esc for the run: it stops here.
      e.stopPropagation();
      e.preventDefault();
      callbacks.current.onClose();
      callbacks.current.returnFocus?.();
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
      style={{ bottom: placed.bottom, top: placed.top, left: placed.left, right: placed.right, maxHeight: cap ? Math.min(cap, placed.maxHeight) : placed.maxHeight }}
      onKeyDown={onKeyDown}
    >
      {children}
    </div>
  );
}
