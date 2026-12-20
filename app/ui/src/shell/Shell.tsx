// The window once it is set up: the sidebar, and the centre column (header, chat or empty chat, and
// the input box). The centre has its own error boundary, so a broken chat leaves the sidebar working.
import { useEffect, useState } from 'react';
import { ChatView } from '../chat/ChatView';
import { Sidebar } from '../sidebar/Sidebar';
import { RAIL_WIDTH, readCollapsed, readWidth, writeCollapsed, writeWidth } from '../sidebar/prefs';
import { useMediaQuery } from '../sidebar/useMediaQuery';
import { useChat, useOpenChat } from '../state/hooks';
import { ComposerSlot } from './ComposerSlot';
import { EmptyChat } from './EmptyChat';
import { ErrorBoundary } from './ErrorBoundary';
import { Frame } from './Frame';
import { Header } from './Header';

/** Under 768 px the sidebar is a drawer. */
const NARROW = '(max-width: 767.98px)';

/** The open chat's column: its turns, and the input box under them. */
function ChatColumn({ id }: { id: string }) {
  const chat = useChat(id);
  if (!chat) return null;
  return (
    <>
      <div className="frame-body">
        <ChatView key={chat.id} chat={chat} />
      </div>
      <ComposerSlot />
    </>
  );
}

export function Shell() {
  const open = useOpenChat();
  const [width, setWidth] = useState(readWidth);
  const [collapsedPref, setCollapsedPref] = useState(readCollapsed);
  const [drawer, setDrawer] = useState(false);
  const narrow = useMediaQuery(NARROW);
  const collapsed = collapsedPref && !narrow;
  // Each chat (or fresh chat) is its own boundary: a broken one is left by choosing another.
  const openKey = open.kind === 'chat' ? `chat:${open.id}` : `fresh:${open.token}`;

  useEffect(() => {
    if (!narrow) setDrawer(false);
  }, [narrow]);

  useEffect(() => {
    if (!drawer) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setDrawer(false);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [drawer]);

  const toggleCollapsed = () => {
    const next = !collapsedPref;
    writeCollapsed(next);
    setCollapsedPref(next);
  };

  return (
    <Frame
      sidebarWidth={collapsed ? RAIL_WIDTH : width}
      collapsed={collapsed}
      narrow={narrow}
      drawerOpen={drawer}
      onCloseDrawer={() => setDrawer(false)}
      sidebar={
        <Sidebar
          collapsed={collapsed}
          narrow={narrow}
          width={width}
          onToggleCollapsed={toggleCollapsed}
          onWidth={(px, commit) => {
            setWidth(px);
            if (commit) writeWidth(px);
          }}
          onPick={() => {
            if (narrow) setDrawer(false);
          }}
        />
      }
    >
      <ErrorBoundary resetKey={openKey}>
        <Header narrow={narrow} onOpenDrawer={() => setDrawer(true)} />
      </ErrorBoundary>
      <ErrorBoundary resetKey={openKey}>
        {open.kind === 'chat' ? <ChatColumn id={open.id} /> : <div className="frame-body"><EmptyChat /></div>}
      </ErrorBoundary>
    </Frame>
  );
}
