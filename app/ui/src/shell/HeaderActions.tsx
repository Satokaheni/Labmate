// The header's menu and the delete it asks about. Rename is the header's own (it edits the title in
// place), so the menu hands it up.
import { useState } from 'react';
import { useApi } from '../api/context';
import { useStore } from '../state/context';
import { errorText } from '../state/helpers';
import { focusBoxSoon } from '../shared/focusBox';
import { DeleteDialog } from './DeleteDialog';
import { HeaderMenu } from './HeaderMenu';

interface Props {
  /** The open chat, or null for a fresh chat (which has no rename or delete). */
  chat: { id: string; title: string; canDelete: boolean } | null;
  folder: string;
  canReveal: boolean;
  onRename: () => void;
  onError: (message: string | null) => void;
}

export function HeaderActions({ chat, folder, canReveal, onRename, onError }: Props) {
  const api = useApi();
  const store = useStore();
  const [deleting, setDeleting] = useState<{ id: string; title: string } | null>(null);

  // The dialog is rendered whatever the menu shows: a delete that is asked for stays asked.
  return (
    <>
      {(chat !== null || canReveal) && (
      <HeaderMenu
        chat={chat !== null}
        canDelete={chat?.canDelete ?? false}
        canReveal={canReveal}
        onRename={onRename}
        onDelete={() => {
          if (chat) setDeleting({ id: chat.id, title: chat.title });
        }}
        onReveal={() => {
          onError(null);
          api.revealFolder(folder).catch((e: unknown) => onError(errorText(e)));
        }}
      />
      )}
      {deleting && (
        <DeleteDialog title={deleting.title} onDelete={() => store.remove(deleting.id)} onClose={() => { setDeleting(null); focusBoxSoon(); }} />
      )}
    </>
  );
}
