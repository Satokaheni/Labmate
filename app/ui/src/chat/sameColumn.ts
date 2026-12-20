// Whether two chats draw the same column. The fields the column does not draw (typing, the queue,
// errors and unread marks) are left out, so typing in the box never draws the chat again.
import type { Chat } from '../state/types';

const NOT_DRAWN = new Set<keyof Chat>(['draft', 'queue', 'error', 'retry', 'unread', 'errorUnseen']);

export function sameColumn(a: Chat, b: Chat): boolean {
  const keys = new Set([...Object.keys(a), ...Object.keys(b)] as (keyof Chat)[]);
  for (const k of keys) {
    if (NOT_DRAWN.has(k)) continue;
    if (!Object.is(a[k], b[k])) return false;
  }
  return true;
}
