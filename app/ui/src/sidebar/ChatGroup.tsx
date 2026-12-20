// A folder's chats: its name to fold them, then up to five chats, with Show more beyond that.
import { useState } from 'react';
import type { FolderGroup } from './order';
import { ChevronDown } from 'lucide-react';
import { ChatRow } from './ChatItem';

const SHOWN = 5;

interface Props {
  group: FolderGroup;
  expanded: boolean;
  /** A search is on: every match shows, and there is no limit. */
  searching: boolean;
  openId: string | null;
  onToggle: () => void;
  onOpen: (id: string) => void;
}

export function ChatGroup({ group, expanded, searching, openId, onToggle, onOpen }: Props) {
  const [all, setAll] = useState(false);
  const { chats } = group;
  const limited = !searching && !all && chats.length > SHOWN;
  const shown = limited ? chats.slice(0, SHOWN) : chats;
  return (
    <section className="chat-group">
      <button type="button" className="group-head" aria-expanded={expanded} title={group.folder} onClick={onToggle}>
        <ChevronDown size={12} aria-hidden="true" />
        <span>{group.label}</span>
      </button>
      {expanded &&
        shown.map((c) => <ChatRow key={c.id} info={c} current={c.id === openId} onOpen={onOpen} />)}
      {expanded && !searching && chats.length > SHOWN && (
        <button type="button" className="show-more" onClick={() => setAll(!all)}>
          {all ? 'Show fewer' : `Show ${chats.length - SHOWN} more`}
        </button>
      )}
    </section>
  );
}
