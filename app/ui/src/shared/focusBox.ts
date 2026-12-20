// Where the focus goes, in one place. The input box takes it when the window is ready, when the open
// chat changes, when the approval card goes, after a rename and after a click on Send, unless the user
// has moved into another field, a menu or a dialog. A row chosen with the keyboard keeps the focus: the
// user is walking through the sidebar.

/** Whether the last thing the user did was a key press (a pointer press sets it back). */
let byKeyboard = false;
if (typeof document !== 'undefined') {
  document.addEventListener('pointerdown', () => (byKeyboard = false), true);
  document.addEventListener('keydown', () => (byKeyboard = true), true);
}

const FIELD = 'input, textarea, select, [contenteditable=""], [contenteditable="true"]';

function movedAway(active: Element): boolean {
  if (active.matches(FIELD)) return true;
  if (active.closest('dialog, [popover]')) return true;
  return byKeyboard && active.closest('.sidebar') !== null;
}

/** `anyway`: the user asked for a new chat, so the box takes the focus from a field or a row too, but not from a dialog. */
export function focusBox(anyway = false): void {
  const box = document.querySelector<HTMLTextAreaElement>('textarea[aria-label="Message Labmate"]');
  if (!box || box.disabled || box.closest('[inert]')) return;
  const active = document.activeElement;
  if (active === box) return;
  if (active && active !== document.body && (anyway ? active.closest('dialog') !== null : movedAway(active))) return;
  box.focus();
}

/** After the click that changes what is on screen has been drawn. */
export function focusBoxSoon(anyway = false): void {
  setTimeout(() => focusBox(anyway), 0);
}
