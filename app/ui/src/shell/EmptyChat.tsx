// A new chat before anything is sent: the mark, one line, the folder it works in (a chip to change it),
// and the input box in the middle.
import { useState } from 'react';
import { useApi } from '../api/context';
import { errorText } from '../state/helpers';
import { useStore } from '../state/context';
import { folderLabels } from '../sidebar/order';
import { useOpenFolder } from '../sidebar/useOpenFolder';
import { Mark } from './Mark';
import { ComposerSlot } from './ComposerSlot';

export function EmptyChat() {
  const api = useApi();
  const store = useStore();
  const folder = useOpenFolder() ?? '';
  const [error, setError] = useState<string | null>(null);

  const pick = async () => {
    setError(null);
    try {
      const picked = await api.chooseFolder();
      if (picked) store.setWorkspace(picked);
    } catch (e) {
      setError(errorText(e));
    }
  };

  const label = folder ? folderLabels([folder]).get(folder) ?? folder : 'Choose a folder';
  return (
    <div className="empty-chat">
      <Mark size={40} />
      <p className="empty-line">Ask about the code in a folder, or give Labmate a goal.</p>
      <button type="button" className="folder-chip" title={folder || undefined} onClick={() => void pick()}>
        {label}
      </button>
      {error && <p role="alert" className="header-error">{error}</p>}
      <div className="empty-composer">
        <ComposerSlot />
      </div>
    </div>
  );
}
