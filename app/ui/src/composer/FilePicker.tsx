// The file picker: the workspace's files that match a query. It opens from the + menu (focus goes
// into the list) or as the user types "@" (focus stays in the box, which forwards its keys here).
import { forwardRef, useEffect, useImperativeHandle, useRef, useState } from 'react';
import { errorText } from '../state/helpers';
import { Menu } from './Menu';
import styles from './composer.module.css';

/** The keys the box hands over while the picker is open. Returns true when the picker used the key. */
export interface PickerHandle {
  key(e: { key: string; preventDefault(): void }): boolean;
}

interface FilePickerProps {
  open: boolean;
  anchor?: HTMLElement | null;
  query: string;
  search: (query: string) => Promise<string[]>;
  focusList: boolean;
  onPick: (path: string) => void;
  onClose: () => void;
}

export const FilePicker = forwardRef<PickerHandle, FilePickerProps>(function FilePicker(
  { open, anchor, query, search, focusList, onPick, onClose },
  ref,
) {
  const [results, setResults] = useState<string[]>([]);
  const [active, setActive] = useState(0);
  const [failed, setFailed] = useState<string | null>(null);
  const latest = useRef(0);

  // Only the newest search may fill the list: a slow answer to an older query is dropped.
  useEffect(() => {
    if (!open) return;
    const token = ++latest.current;
    search(query).then(
      (list) => {
        if (token !== latest.current) return;
        setResults(list);
        setActive(0);
        setFailed(null);
      },
      (e: unknown) => {
        if (token === latest.current) setFailed(errorText(e));
      },
    );
  }, [open, query, search]);

  useImperativeHandle(
    ref,
    () => ({
      key(e) {
        if (!open) return false;
        if (e.key === 'Escape') {
          e.preventDefault();
          onClose();
          return true;
        }
        if (results.length === 0) return false;
        if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
          e.preventDefault();
          const step = e.key === 'ArrowDown' ? 1 : -1;
          setActive((a) => (a + step + results.length) % results.length);
          return true;
        }
        if (e.key === 'Enter' || e.key === 'Tab') {
          e.preventDefault();
          onPick(results[active]);
          return true;
        }
        return false;
      },
    }),
    [open, results, active, onPick, onClose],
  );

  if (!open) return null;
  return (
    <Menu anchor={anchor ?? null} label="Files" role="listbox" focusFirst={focusList} onClose={onClose}>
      {failed !== null && <p className={styles.note}>{failed}</p>}
      {failed === null && results.length === 0 && <p className={styles.note}>No matching files</p>}
      {results.map((path, i) => (
        <button
          key={path}
          type="button"
          role="option"
          aria-selected={i === active}
          className={styles.item}
          onMouseEnter={() => setActive(i)}
          onClick={() => onPick(path)}
        >
          <span className={styles.mono}>{path}</span>
        </button>
      ))}
    </Menu>
  );
});
