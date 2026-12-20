// The open chat's turns. Typing, the queue, errors and unread marks don't draw it again.
import { memo } from 'react';
import { ChatView } from '../chat/ChatView';
import { sameColumn } from '../chat/sameColumn';
import { useChat } from '../state/hooks';

/** Exported for its test, which counts how often it draws. */
export const Column = memo(ChatView, (prev, next) => sameColumn(prev.chat, next.chat));

export function ChatColumn({ id }: { id: string }) {
  const chat = useChat(id);
  // A key per chat: another chat starts at its own bottom, not at the old one's scroll position.
  return chat ? <Column key={chat.id} chat={chat} /> : null;
}
