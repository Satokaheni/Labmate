// A new chat before anything is sent: the mark, one line, and the folder it works in (a chip to change
// it). The input box follows right under it, see Shell.
import { useStore } from '../state/context';
import { folderLabels } from '../sidebar/order';
import { useOpenFolder } from '../sidebar/useOpenFolder';
import { Mark } from './Mark';

export function EmptyChat() {
  const store = useStore();
  const folder = useOpenFolder() ?? '';

  const label = folder ? folderLabels([folder]).get(folder) ?? folder : '';
  return (
    <div className="empty-chat">
      <Mark size={40} />
      <p className="empty-line">Ask about the code in a folder, or give Labmate a goal.</p>
      {/* With no folder, the box says what to do: it has its own button. */}
      {folder !== '' && (
        <button type="button" className="folder-chip" title={folder} onClick={() => void store.chooseFolder()}>
          {label}
        </button>
      )}
    </div>
  );
}
