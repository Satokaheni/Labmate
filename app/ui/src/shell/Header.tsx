// The header over the chat: the folder and the title as a breadcrumb, and a menu with Rename, Delete
// (which asks first) and Show in Finder. A narrow window also gets the button that opens the drawer.
import { useState, type RefObject } from 'react';
import { Menu } from 'lucide-react';
import { folderLabels, normalizeFolder } from '../sidebar/order';
import { useOpenFolder } from '../sidebar/useOpenFolder';
import { useChatList, useOpenChat, useSelected } from '../state/hooks';
import { Crumb } from './Crumb';
import { HeaderActions } from './HeaderActions';
import { RenameField } from './RenameField';

interface Props {
  narrow: boolean;
  onOpenDrawer: () => void;
  drawerButton?: RefObject<HTMLButtonElement | null>;
}

/** The folder's name as the sidebar shows it: the same disambiguation against the other folders in the list. */
function labelAmong(others: string[], folder: string): string {
  const key = normalizeFolder(folder);
  const all = [...new Set([...others.filter((f) => f !== '').map(normalizeFolder), key])];
  return folderLabels(all).get(key) ?? folder;
}

/** What the header shows for the open chat (or the fresh chat), and what its menu may do. */
function useHeaderFacts() {
  const open = useOpenChat();
  const list = useChatList();
  const folder = useOpenFolder() ?? '';
  const id = open.kind === 'chat' ? open.id : '';
  // Only the two facts the menu needs are read, so the header does not render for every piece of a reply.
  const running = useSelected((s) => s.chats[id]?.running === true);
  const pending = useSelected((s) => (s.chats[id]?.pending ?? null) !== null);
  const info = open.kind === 'chat' ? list.find((c) => c.id === open.id) : undefined;
  const isChat = open.kind === 'chat';
  return {
    id: open.kind === 'chat' ? open.id : '',
    isChat,
    folder,
    folderLabel: folder ? labelAmong(list.map((c) => c.workspace), folder) : '',
    title: isChat ? info?.title ?? '' : 'New chat',
    canDelete: isChat && !running && !pending,
    // Only a saved chat has a folder to show in Finder; a fresh chat has none to show yet.
    canReveal: isChat && folder !== '' && info?.workspace_exists !== false,
  };
}

export function Header({ narrow, onOpenDrawer, drawerButton }: Props) {
  const { id, isChat, folder, folderLabel, title, canDelete, canReveal } = useHeaderFacts();
  // The chat being renamed, by id: a rename stays with the chat it was typed for.
  const [renaming, setRenaming] = useState<string | null>(null);
  // An error belongs to the chat it came from, and is not shown on another.
  const [failed, setFailed] = useState<{ id: string; message: string } | null>(null);
  const shown = failed !== null && failed.id === id ? failed.message : null;

  return (
    <>
    <header className="frame-header" data-tauri-drag-region>
      {narrow && (
        <button ref={drawerButton} type="button" className="icon-button" aria-label="Show chats" onClick={onOpenDrawer}>
          <Menu size={16} aria-hidden="true" />
        </button>
      )}
      <Crumb
        folder={folder}
        folderLabel={folderLabel}
        title={title}
        editor={
          isChat && renaming === id ? (
            <RenameField
              key={id}
              id={id}
              title={title}
              onDone={() => setRenaming(null)}
              onError={(message) => setFailed({ id, message })}
            />
          ) : null
        }
      />
      <HeaderActions
        chat={isChat ? { id, title, canDelete } : null}
        folder={folder}
        canReveal={canReveal}
        onRename={() => {
          setFailed(null);
          setRenaming(id);
        }}
        onError={(message) => setFailed(message === null ? null : { id, message })}
      />
    </header>
      {shown !== null && (
        <div role="alert" className="header-error-bar">
          <span>{shown}</span>
          <button type="button" className="icon-button" aria-label="Close" onClick={() => setFailed(null)}>
            ×
          </button>
        </div>
      )}
    </>
  );
}
