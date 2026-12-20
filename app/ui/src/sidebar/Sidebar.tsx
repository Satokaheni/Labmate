// The sidebar: the brand, New chat, search, the chats by folder, and the theme control. Collapsed,
// it is a rail with the mark, New chat and the toggle.
import { useMemo, useState } from 'react';
import { PanelLeftClose, PanelLeftOpen, Plus } from 'lucide-react';
import { Mark } from '../shell/Mark';
import { useStore } from '../state/context';
import { useChatList, useOpenChat } from '../state/hooks';
import { focusBoxSoon } from '../shared/focusBox';
import { StateMark } from './StateMark';
import { useLiveState } from './useLiveState';
import { ChatGroup } from './ChatGroup';
import { NotSent } from './NotSent';
import { Resizer } from './Resizer';
import { SearchField } from './SearchField';
import { ThemeSwitch } from './ThemeSwitch';
import { filterChats, groupChats } from './order';
import { readFolded, writeFolded } from './prefs';
import { isMacPlatform, useNewChatShortcut } from './shortcut';
import { newChatFolder } from './openFolder';

export interface SidebarProps {
  /** The rail: only the mark, New chat and the toggle. */
  collapsed: boolean;
  /** A narrow window: the sidebar is a drawer, so there is no toggle or drag handle. */
  narrow: boolean;
  width: number;
  onToggleCollapsed: () => void;
  onWidth: (px: number, commit: boolean) => void;
  /** A chat was chosen or a new one started: a drawer closes. */
  onPick: () => void;
}

export function Sidebar({ collapsed, narrow, width, onToggleCollapsed, onWidth, onPick }: SidebarProps) {
  const store = useStore();
  const list = useChatList();
  const live = useLiveState(null);
  const open = useOpenChat();
  const [query, setQuery] = useState('');
  const [folded, setFolded] = useState<string[]>(readFolded);
  const foldedSet = useMemo(() => new Set(folded), [folded]);
  const searching = query.trim() !== '';

  const newChat = () => {
    store.newChat(newChatFolder(store.getState()) || undefined);
    // The drawer, when it is open, closes: the new chat is the page now.
    onPick();
    focusBoxSoon(true);
  };
  useNewChatShortcut(newChat);

  const groups = useMemo(() => groupChats(searching ? filterChats(list, query) : list), [list, query, searching]);
  const openId = open.kind === 'chat' ? open.id : null;
  const shortcut = isMacPlatform() ? '⌘N' : 'Ctrl N';

  const toggleFold = (folder: string) => {
    const next = folded.includes(folder) ? folded.filter((f) => f !== folder) : [...folded, folder];
    setFolded(next);
    writeFolded(next);
  };

  const openRow = (id: string) => {
    store.openChat(id);
    onPick();
    focusBoxSoon();
  };

  return (
    <div className="sidebar" data-rail={collapsed ? 'true' : 'false'}>
      <div className="sidebar-head">
        <div className="brand">
          <Mark size={20} />
          {!collapsed && <span>Labmate</span>}
          {collapsed && <StateMark state={live} />}
        </div>
        {!narrow && (
          <button
            type="button"
            className="icon-button"
            aria-label={collapsed ? 'Show sidebar' : 'Hide sidebar'}
            title={collapsed ? 'Show sidebar' : 'Hide sidebar'}
            onClick={onToggleCollapsed}
          >
            {collapsed ? <PanelLeftOpen size={16} aria-hidden="true" /> : <PanelLeftClose size={16} aria-hidden="true" />}
          </button>
        )}
      </div>

      <button
        type="button"
        className="new-chat"
        aria-label="New chat"
        title={`New chat (${shortcut})`}
        onClick={() => {
          newChat();
          onPick();
        }}
      >
        <Plus size={15} aria-hidden="true" />
        {!collapsed && (
          <>
            <span>New chat</span>
            <kbd>{shortcut}</kbd>
          </>
        )}
      </button>

      {!collapsed && (
        <>
          <SearchField value={query} onChange={setQuery} />
          <div className="sidebar-list">
            {!searching && <NotSent />}
            {groups.length === 0 && <p className="sidebar-empty">{searching ? 'No chats match.' : 'No chats yet.'}</p>}
            {groups.map((g) => (
              <ChatGroup
                key={g.folder}
                group={g}
                expanded={searching || !foldedSet.has(g.folder)}
                searching={searching}
                openId={openId}
                onToggle={() => toggleFold(g.folder)}
                onOpen={openRow}
              />
            ))}
          </div>
          <div className="sidebar-foot">
            <ThemeSwitch />
          </div>
          {!narrow && <Resizer width={width} onChange={(px) => onWidth(px, false)} onCommit={(px) => onWidth(px, true)} />}
        </>
      )}
    </div>
  );
}
