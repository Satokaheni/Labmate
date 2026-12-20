// The key of what is on screen: a chat by its id, a fresh chat by its token.
import type { OpenChat } from '../state/model';

export function keyOf(open: OpenChat): string {
  return open.kind === 'chat' ? `chat:${open.id}` : `fresh:${open.token}`;
}
