// One chat's row in the sidebar. `ChatRow` reads the chat's state from the store.
import type { ConversationInfo } from '../bindings/ConversationInfo';
import { StateMark } from './StateMark';
import { useLiveState, type LiveState } from './useLiveState';

interface ItemProps {
  title: string;
  current: boolean;
  state: LiveState | null;
  onOpen: () => void;
}

export function ChatItem({ title, current, state, onOpen }: ItemProps) {
  return (
    <button type="button" data-row="chat" className="chat-item" aria-current={current ? 'page' : undefined} title={title} onClick={onOpen}>
      <span className="chat-title">{title || 'New chat'}</span>
      <StateMark state={state} />
    </button>
  );
}

interface RowProps {
  info: ConversationInfo;
  current: boolean;
  onOpen: (id: string) => void;
}

export function ChatRow({ info, current, onOpen }: RowProps) {
  const state = useLiveState([info.id]);
  return (
    <ChatItem
      title={info.title}
      current={current}
      state={state}
      onOpen={() => onOpen(info.id)}
    />
  );
}
