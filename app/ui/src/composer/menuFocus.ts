// Arrow keys between a menu's items: the item list is read from the DOM when a key is pressed.
const ITEMS = '[role="menuitem"],[role="menuitemradio"],[role="option"]';

/** Moves focus to the next or previous enabled item, wrapping; Home and End go to the ends. */
export function moveFocus(root: HTMLElement, key: string): boolean {
  const items = Array.from(root.querySelectorAll<HTMLElement>(ITEMS)).filter((el) => !(el as HTMLButtonElement).disabled);
  if (items.length === 0) return false;
  const at = items.indexOf(document.activeElement as HTMLElement);
  const last = items.length - 1;
  let next: number;
  if (key === 'ArrowDown') next = at < 0 || at === last ? 0 : at + 1;
  else if (key === 'ArrowUp') next = at <= 0 ? last : at - 1;
  else if (key === 'Home') next = 0;
  else if (key === 'End') next = last;
  else return false;
  items[next].focus();
  return true;
}
