// The permission pill: the mode in plain words, with a menu of the three modes. Full access has a
// warning dot, because it runs every command without asking.
import { useRef, useState } from 'react';
import type { StartArgs } from '../bindings/StartArgs';
import { modeLabel } from './labels';
import { Menu } from '../shared/Menu';
import menu from '../shared/menu.module.css';
import styles from './composer.module.css';

type Mode = StartArgs['mode'];

const MODES: Array<{ mode: Mode; line: string }> = [
  { mode: 'read-only', line: 'Reads and searches; refuses edits and commands' },
  { mode: 'workspace-write', line: 'Edits files in the folder; asks before commands' },
  { mode: 'full-access', line: 'Runs every command without asking' },
];

interface ModePillProps {
  mode: Mode;
  running: boolean;
  onChoose: (mode: Mode) => void;
  onDone?: () => void;
}

export function ModePill({ mode, running, onChoose, onDone }: ModePillProps) {
  const [open, setOpen] = useState(false);
  const anchor = useRef<HTMLButtonElement>(null);
  const label = modeLabel(mode);

  return (
    <>
      <button
        ref={anchor}
        type="button"
        className={styles.pill}
        aria-label={`Permission: ${label}`}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        {mode === 'full-access' && <span className={styles.dot} data-dot="warn" aria-hidden="true" />}
        {label} <span aria-hidden="true">▾</span>
      </button>
      {open && (
        <Menu anchor={anchor.current} label="Permission" align="left" onClose={() => setOpen(false)} returnFocus={onDone}>
          {MODES.map((m) => (
            <button
              key={m.mode}
              type="button"
              role="menuitemradio"
              aria-checked={m.mode === mode}
              className={menu.item}
              onClick={() => {
                setOpen(false);
                onChoose(m.mode);
                onDone?.();
              }}
            >
              <span className={menu.itemText}>
                <span>{modeLabel(m.mode)}</span>
                <span className={menu.detail}>{m.line}</span>
              </span>
            </button>
          ))}
          {running && <p className={menu.note}>Applies to your next message</p>}
        </Menu>
      )}
    </>
  );
}
