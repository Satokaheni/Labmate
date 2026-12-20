// The chat's menu. Rename and Delete belong to a saved chat; Show in Finder to any chat with a folder.
// Delete is off while the chat runs, and says why.
import { useEffect, useRef, useState } from 'react';
import { Ellipsis } from 'lucide-react';
import { STOP_FIRST } from './notices';

interface Props {
  chat: boolean;
  canDelete: boolean;
  canReveal: boolean;
  onRename: () => void;
  onDelete: () => void;
  onReveal: () => void;
}

export function HeaderMenu({ chat, canDelete, canReveal, onRename, onDelete, onReveal }: Props) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => {
      if (!ref.current?.contains(e.target as Node)) setOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setOpen(false);
    };
    document.addEventListener('mousedown', onDown);
    window.addEventListener('keydown', onKey);
    return () => {
      document.removeEventListener('mousedown', onDown);
      window.removeEventListener('keydown', onKey);
    };
  }, [open]);

  const pick = (fn: () => void) => () => {
    setOpen(false);
    fn();
  };

  return (
    <div className="menu" ref={ref}>
      <button
        type="button"
        className="icon-button"
        aria-label="Chat menu"
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen((o) => !o)}
      >
        <Ellipsis size={16} aria-hidden="true" />
      </button>
      {open && (
        <div role="menu" className="menu-list">
          {chat && (
            <button type="button" role="menuitem" onClick={pick(onRename)}>
              Rename
            </button>
          )}
          {chat && (
            <button type="button" role="menuitem" disabled={!canDelete} onClick={pick(onDelete)}>
              <span>Delete</span>
              {!canDelete && <small>{STOP_FIRST}</small>}
            </button>
          )}
          {canReveal && (
            <button type="button" role="menuitem" onClick={pick(onReveal)}>
              Show in Finder
            </button>
          )}
        </div>
      )}
    </div>
  );
}
