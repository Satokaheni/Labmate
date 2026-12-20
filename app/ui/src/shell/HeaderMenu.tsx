// The chat's menu. Rename and Delete belong to a saved chat; Show in Finder to a saved chat with a folder.
// Delete is off while the chat runs, and says why. It is the composer's menu, so Esc, the arrow keys and
// focus behave the same here.
import { useRef, useState } from 'react';
import { Ellipsis } from 'lucide-react';
import { Menu } from '../composer/Menu';
import styles from '../composer/composer.module.css';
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
  const trigger = useRef<HTMLButtonElement>(null);

  const pick = (fn: () => void) => () => {
    setOpen(false);
    fn();
  };

  return (
    <div className="menu">
      <button
        ref={trigger}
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
        <Menu anchor={trigger.current} label="Chat menu" align="right" placement="below" onClose={() => setOpen(false)} returnFocus={() => trigger.current?.focus()}>
          {chat && (
            <button type="button" role="menuitem" className={styles.item} onClick={pick(onRename)}>
              Rename
            </button>
          )}
          {chat && (
            <button type="button" role="menuitem" className={styles.item} disabled={!canDelete} onClick={pick(onDelete)}>
              <span className={styles.itemText}>
                <span>Delete</span>
                {!canDelete && <span className={styles.detail}>{STOP_FIRST}</span>}
              </span>
            </button>
          )}
          {canReveal && (
            <button type="button" role="menuitem" className={styles.item} onClick={pick(onReveal)}>
              Show in Finder
            </button>
          )}
        </Menu>
      )}
    </div>
  );
}
