// Key rules for the input box, as plain functions so they can be tested without a browser.

/** The parts of a keyboard event the rules read. */
export interface KeyInfo {
  key: string;
  shiftKey: boolean;
  isComposing: boolean;
  keyCode: number;
}

/** Esc twice this close together stops a run. */
export const DOUBLE_ESC_MS = 600;

/** A message counts only when it has something other than spaces. */
export function sendable(text: string): boolean {
  return text.trim() !== '';
}

/**
 * What Enter does. While an input method is composing, Enter belongs to the input method: WebKit
 * reports the key that ends a composition as keyCode 229, so that counts too.
 */
export function enterKey(key: KeyInfo, text: string): 'send' | 'newline' | 'ignore' {
  if (key.isComposing || key.keyCode === 229) return 'ignore';
  if (key.key !== 'Enter') return 'ignore';
  if (key.shiftKey) return 'newline';
  return sendable(text) ? 'send' : 'ignore';
}

/** Tracks Esc presses: the second within DOUBLE_ESC_MS stops. `at` is what to remember for the next press. */
export function escapeKey(lastAt: number | null, now: number): { stop: boolean; at: number | null } {
  if (lastAt !== null && now - lastAt <= DOUBLE_ESC_MS) return { stop: true, at: null };
  return { stop: false, at: now };
}

/** Up in an empty box brings back the last message. */
export function recallKey(key: { key: string; isComposing: boolean }, text: string): boolean {
  return key.key === 'ArrowUp' && !key.isComposing && text === '';
}
