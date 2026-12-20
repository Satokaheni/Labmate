// One chat's row in the sidebar. `ChatRow` reads the chat's running and unread state from the store.
import type { ConversationInfo } from '../bindings/ConversationInfo';
import { useChat } from '../state/hooks';

interface ItemProps {
  title: string;
  current: boolean;
  running: boolean;
  unread: boolean;
  onOpen: () => void;
}

export function ChatItem({ title, current, running, unread, onOpen }: ItemProps) {
  return (
    <button type="button" data-row="chat" className="chat-item" aria-current={current ? 'page' : undefined} title={title} onClick={onOpen}>
      <span className="chat-title">{title || 'New chat'}</span>
      {running && <span role="status" aria-label="Running" className="spinner" />}
      {unread && !running && <span role="img" aria-label="Unread" className="unread-dot" />}
    </button>
  );
}

interface RowProps {
  info: ConversationInfo;
  current: boolean;
  onOpen: (id: string) => void;
}

export function ChatRow({ info, current, onOpen }: RowProps) {
  const chat = useChat(info.id);
  return (
    <ChatItem
      title={info.title}
      current={current}
      running={chat?.running === true}
      unread={chat?.unread === true}
      onOpen={() => onOpen(info.id)}
    />
  );
}
