// A folder's chats: its name to fold them, then up to five chats, with Show more beyond that.
import { useState, useSyncExternalStore } from 'react';
import type { ConversationInfo } from '../bindings/ConversationInfo';
import type { FolderGroup } from './order';
import { ChevronDown } from 'lucide-react';
import { ChatRow } from './ChatItem';
import { useStore } from '../state/context';

const SHOWN = 5;

/** The most telling state among these chats: running beats unread, and neither is null. */
function useLiveState(ids: string[]): 'running' | 'unread' | null {
  const store = useStore();
  return useSyncExternalStore(store.subscribe, () => {
    const s = store.getState();
    let unread = false;
    for (const id of ids) {
      const c = s.chats[id];
      if (c?.running) return 'running';
      if (c?.unread) unread = true;
    }
    return unread ? 'unread' : null;
  });
}

interface Props {
  group: FolderGroup;
  expanded: boolean;
  /** A search is on: every match shows, and there is no limit. */
  searching: boolean;
  openId: string | null;
  onToggle: () => void;
  onOpen: (id: string) => void;
}

/** The chats a group shows: the first five, and the open chat even when it is past them. */
function visibleChats(chats: ConversationInfo[], limited: boolean, openId: string | null): ConversationInfo[] {
  if (!limited) return chats;
  const first = chats.slice(0, SHOWN);
  const open = openId === null || first.some((c) => c.id === openId) ? undefined : chats.find((c) => c.id === openId);
  return open ? [...first, open] : first;
}

export function ChatGroup({ group, expanded, searching, openId, onToggle, onOpen }: Props) {
  const [all, setAll] = useState(false);
  const { chats } = group;
  const live = useLiveState(chats.map((c) => c.id));
  const limited = !searching && !all && chats.length > SHOWN;
  const shown = visibleChats(chats, limited, openId);
  return (
    <section className="chat-group">
      {/* A search shows every match, so a group cannot fold then. */}
      <button type="button" className="group-head" aria-expanded={expanded} disabled={searching} title={group.folder} onClick={onToggle}>
        <ChevronDown size={12} aria-hidden="true" />
        <span className="group-label">{group.label}</span>
        {!expanded && live === 'running' && <span role="status" aria-label="Running" className="spinner" />}
        {!expanded && live === 'unread' && <span role="img" aria-label="Unread" className="unread-dot" />}
      </button>
      {expanded &&
        shown.map((c) => <ChatRow key={c.id} info={c} current={c.id === openId} onOpen={onOpen} />)}
      {expanded && !searching && chats.length > shown.length && (
        <button type="button" className="show-more" onClick={() => setAll(!all)}>
          {all ? 'Show fewer' : `Show ${chats.length - shown.length} more`}
        </button>
      )}
    </section>
  );
}
