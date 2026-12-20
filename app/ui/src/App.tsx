import { memo } from 'react';
import type { Api } from './api/types';
import { ApiProvider } from './api/context';
import { StoreProvider } from './state/context';
import { useStore } from './state/context';
import { useChat, useOpenChat, useStartError } from './state/hooks';
import { sameColumn } from './chat/sameColumn';
import { ChatView } from './chat/ChatView';
import { Frame } from './shell/Frame';
import { Composer } from './composer/Composer';
import styles from './App.module.css';
import { Mark } from './shell/Mark';

/** Says why the store could not start, with a way to try again. The window is up either way. */
export function StartNotice() {
  const store = useStore();
  const error = useStartError();
  if (error === null) return null;
  return (
    <div role="alert" className="start-notice">
      <p>Labmate could not start: {error}</p>
      <button type="button" onClick={() => void store.start()}>
        Try again
      </button>
    </div>
  );
}

export const ChatColumn = memo(ChatView, (prev, next) => sameColumn(prev.chat, next.chat));

/** The chat on screen. A fresh chat, not yet started, has no column yet. */
function OpenChatView() {
  const open = useOpenChat();
  const chat = useChat(open.kind === 'chat' ? open.id : '');
  if (open.kind !== 'chat' || !chat) return null;
  return <ChatColumn chat={chat} />;
}

export function App({ api }: { api: Api }) {
  return (
    <ApiProvider api={api}>
      <StoreProvider>
        <StartNotice />
        <Frame
          sidebar={
            <div className="brand">
              <Mark size={20} />
              <span>Labmate</span>
            </div>
          }
        >
          <div className={styles.column}>
            <div className={styles.pane}>
              <OpenChatView />
            </div>
            <Composer />
          </div>
        </Frame>
      </StoreProvider>
    </ApiProvider>
  );
}
