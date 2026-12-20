// The window once it is set up: the sidebar, and the centre column (header, chat or empty chat, and
// the input box). The centre has its own error boundary, so a broken chat leaves the sidebar working.
import { useEffect, useRef, useState } from 'react';
import { StatusLine } from './StatusLine';
import { Composer } from '../composer/Composer';
import { Sidebar } from '../sidebar/Sidebar';
import { RAIL_WIDTH, readCollapsed, readWidth, writeCollapsed, writeWidth } from '../sidebar/prefs';
import { useMediaQuery } from '../sidebar/useMediaQuery';
import { useStore } from '../state/context';
import { useOpenChat } from '../state/hooks';
import { keyOf } from '../shared/chatKey';
import { ChatColumn } from './ChatColumn';
import { EmptyChat } from './EmptyChat';
import { ErrorBoundary } from './ErrorBoundary';
import { Frame } from './Frame';
import { Header } from './Header';

/** Under 768 px the sidebar is a drawer. */
const NARROW = '(max-width: 767.98px)';

export function Shell() {
  const store = useStore();
  const open = useOpenChat();
  const [width, setWidth] = useState(readWidth);
  const [collapsedPref, setCollapsedPref] = useState(readCollapsed);
  const [drawer, setDrawer] = useState(false);
  const narrow = useMediaQuery(NARROW);
  const sidebarRef = useRef<HTMLElement>(null);
  const drawerButton = useRef<HTMLButtonElement>(null);
  const wasOpen = useRef(false);
  // Coming back to the window reads the list again: the command line may have continued a chat.
  useEffect(() => {
    const onFocus = () => void store.refreshList();
    window.addEventListener('focus', onFocus);
    return () => window.removeEventListener('focus', onFocus);
  }, [store]);
  const collapsed = collapsedPref && !narrow;
  // Each chat (or fresh chat) is its own boundary: a broken one is left by choosing another.
  const openKey = keyOf(open);

  useEffect(() => {
    if (!narrow) setDrawer(false);
  }, [narrow]);

  // Focus goes into the drawer when it opens, and back to its button when it closes.
  useEffect(() => {
    if (drawer) sidebarRef.current?.querySelector<HTMLElement>('button:not(:disabled)')?.focus();
    else if (wasOpen.current) drawerButton.current?.focus();
    wasOpen.current = drawer;
  }, [drawer]);

  useEffect(() => {
    if (!drawer) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !e.defaultPrevented) {
        e.preventDefault();
        setDrawer(false);
      }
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
      sidebarRef={sidebarRef}
      sidebar={
        <ErrorBoundary resetKey="sidebar" fallback={() => <p className="boundary-detail" role="alert">The chat list couldn't be drawn.</p>}>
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
        </ErrorBoundary>
      }
    >
      <ErrorBoundary resetKey={openKey}>
        <Header narrow={narrow} onOpenDrawer={() => setDrawer(true)} drawerButton={drawerButton} />
      </ErrorBoundary>
      {/* One input box for every chat: it stays mounted when a new chat becomes a real one, so the
          focus and the caret stay where they are. The layout alone moves it to the middle or the foot. */}
      <main className={open.kind === 'chat' ? 'centre' : 'centre centre-empty'}>
        <div className="frame-body">
          <ErrorBoundary resetKey={openKey}>
            {open.kind === 'chat' ? <ChatColumn id={open.id} /> : <EmptyChat />}
          </ErrorBoundary>
        </div>
        <ErrorBoundary resetKey="box" fallback={() => <p className="boundary-detail" role="alert">The input box couldn't be drawn.</p>}>
          <Composer />
        </ErrorBoundary>
        <StatusLine />
      </main>
    </Frame>
  );
}
