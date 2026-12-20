// The + menu: mention a file in the message, or choose the folder. A chat keeps its folder, so
// the folder choice is off once the chat has a message.
import { useRef } from 'react';
import { Menu } from '../shared/Menu';
import menu from '../shared/menu.module.css';
import styles from './composer.module.css';

interface PlusMenuProps {
  open: boolean;
  onOpen: (open: boolean) => void;
  canMention: boolean;
  folderLocked: boolean;
  onMention: () => void;
  onChooseFolder: () => void;
  onClose: () => void;
  returnFocus?: () => void;
}

export function PlusMenu({ open, onOpen, canMention, folderLocked, onMention, onChooseFolder, onClose, returnFocus }: PlusMenuProps) {
  const anchor = useRef<HTMLButtonElement>(null);
  return (
    <>
      <button
        ref={anchor}
        type="button"
        className={styles.plus}
        aria-label="Add to message"
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => onOpen(!open)}
      >
        +
      </button>
      {open && (
        <Menu anchor={anchor.current} label="Add to message" align="left" onClose={onClose} returnFocus={returnFocus}>
          <button type="button" role="menuitem" className={menu.item} disabled={!canMention} onClick={onMention}>
            Mention a file
          </button>
          <button type="button" role="menuitem" className={menu.item} disabled={folderLocked} onClick={onChooseFolder}>
            <span className={menu.itemText}>
              <span>Choose workspace</span>
              {folderLocked && <span className={menu.detail}>A chat keeps its folder</span>}
            </span>
          </button>
        </Menu>
      )}
    </>
  );
}
