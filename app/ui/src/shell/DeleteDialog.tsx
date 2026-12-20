// Asks before a chat is deleted, in the app's own dialog. A refusal from the store is shown in it.
import { useEffect, useRef, useState } from 'react';
import { errorText } from '../state/helpers';
import { visibleText } from '../shared/visibleText';
import { deleteQuestion } from './notices';

interface Props {
  title: string;
  onDelete: () => Promise<void>;
  onClose: () => void;
}

export function DeleteDialog({ title, onDelete, onClose }: Props) {
  const ref = useRef<HTMLDialogElement>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    // jsdom has no showModal: the open attribute stands in for it there.
    if (typeof el.showModal === 'function') el.showModal();
    else el.setAttribute('open', '');
  }, []);

  const remove = async () => {
    setBusy(true);
    setError(null);
    try {
      await onDelete();
      onClose();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <dialog ref={ref} className="delete-dialog" aria-labelledby="delete-title" onCancel={(e) => {
        // Esc while the delete is on its way does not close the question.
        if (busy) e.preventDefault();
        else onClose();
      }}>
      <p id="delete-title" className="dialog-text">
        {deleteQuestion(visibleText(title).text)}
      </p>
      {error && (
        <p role="alert" className="header-error">
          {error}
        </p>
      )}
      <div className="dialog-actions">
        <button type="button" className="secondary-button" disabled={busy} onClick={onClose}>
          Cancel
        </button>
        <button type="button" className="danger-button" disabled={busy} onClick={() => void remove()}>
          Delete
        </button>
      </div>
    </dialog>
  );
}
