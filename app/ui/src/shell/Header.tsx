// The header over the chat: the folder and the title as a breadcrumb, and a menu with Rename, Delete
// (which asks first) and Show in Finder. A narrow window also gets the button that opens the drawer.
import { useState } from 'react';
import { Menu } from 'lucide-react';
import { folderLabels } from '../sidebar/order';
import { useOpenFolder } from '../sidebar/useOpenFolder';
import { useChat, useChatList, useOpenChat } from '../state/hooks';
import { Crumb } from './Crumb';
import { HeaderActions } from './HeaderActions';
import { RenameField } from './RenameField';

interface Props {
  narrow: boolean;
  onOpenDrawer: () => void;
}

/** What the header shows for the open chat (or the fresh chat), and what its menu may do. */
function useHeaderFacts() {
  const open = useOpenChat();
  const list = useChatList();
  const folder = useOpenFolder() ?? '';
  const chat = useChat(open.kind === 'chat' ? open.id : '');
  const info = open.kind === 'chat' ? list.find((c) => c.id === open.id) : undefined;
  const isChat = open.kind === 'chat';
  return {
    id: open.kind === 'chat' ? open.id : '',
    isChat,
    folder,
    folderLabel: folder ? folderLabels([folder]).get(folder) ?? folder : '',
    title: isChat ? info?.title ?? '' : 'New chat',
    canDelete: isChat && chat?.running !== true && (chat?.pending ?? null) === null,
    canReveal: folder !== '' && info?.workspace_exists !== false,
  };
}

export function Header({ narrow, onOpenDrawer }: Props) {
  const { id, isChat, folder, folderLabel, title, canDelete, canReveal } = useHeaderFacts();
  const [renaming, setRenaming] = useState(false);
  const [error, setError] = useState<string | null>(null);

  return (
    <header className="frame-header" data-tauri-drag-region>
      {narrow && (
        <button type="button" className="icon-button" aria-label="Show chats" onClick={onOpenDrawer}>
          <Menu size={16} aria-hidden="true" />
        </button>
      )}
      <Crumb
        folder={folder}
        folderLabel={folderLabel}
        title={title}
        editor={
          isChat && renaming ? (
            <RenameField
              id={id}
              title={title}
              onDone={() => setRenaming(false)}
              onError={(message) => setError(message)}
            />
          ) : null
        }
      />
      {error && <span role="alert" className="header-error">{error}</span>}
      <HeaderActions
        chat={isChat ? { id, title, canDelete } : null}
        folder={folder}
        canReveal={canReveal}
        onRename={() => {
          setError(null);
          setRenaming(true);
        }}
        onError={setError}
      />
    </header>
  );
}
