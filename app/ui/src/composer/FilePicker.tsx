// The file picker: the workspace's files that match a query, opened by "@" typed in the box. Focus
// stays in the box, which hands its keys here. Results of an older query never show: the list is
// emptied when the query changes, and Enter does nothing until the new results are in.
import { forwardRef, useEffect, useImperativeHandle, useRef, useState } from 'react';
import { errorText } from '../state/helpers';
import { Menu } from '../shared/Menu';
import { visibleText } from '../shared/visibleText';
import styles from '../shared/menu.module.css';

/** The keys the box hands over while the picker is open. Returns true when the picker used the key. */
export interface PickerHandle {
  key(e: { key: string; preventDefault(): void }): boolean;
}

interface FilePickerProps {
  open: boolean;
  anchor?: HTMLElement | null;
  align?: 'left' | 'right';
  query: string;
  search: (query: string) => Promise<string[]>;
  onPick: (path: string) => void;
  onClose: () => void;
}

export const FilePicker = forwardRef<PickerHandle, FilePickerProps>(function FilePicker(
  { open, anchor, align = 'right', query, search, onPick, onClose },
  ref,
) {
  const [results, setResults] = useState<string[]>([]);
  const [loading, setLoading] = useState(true);
  const [active, setActive] = useState(0);
  const [failed, setFailed] = useState<string | null>(null);
  const latest = useRef(0);

  // Only the newest search may fill the list: a slow answer to an older query is dropped.
  useEffect(() => {
    if (!open) return;
    const token = ++latest.current;
    setResults([]);
    setLoading(true);
    setFailed(null);
    search(query).then(
      (list) => {
        if (token !== latest.current) return;
        setResults(list);
        setActive(0);
        setLoading(false);
      },
      (e: unknown) => {
        if (token !== latest.current) return;
        setFailed(errorText(e));
        setLoading(false);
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
        if (e.key === 'Enter' || e.key === 'Tab') {
          // Until the results of this query are in, Enter must not pick from an older list.
          if (loading) {
            e.preventDefault();
            return true;
          }
          if (results.length === 0) return false;
          e.preventDefault();
          if (!unsafeName(results[active])) onPick(results[active]);
          return true;
        }
        if (results.length > 0 && (e.key === 'ArrowDown' || e.key === 'ArrowUp')) {
          e.preventDefault();
          const step = e.key === 'ArrowDown' ? 1 : -1;
          setActive((a) => (a + step + results.length) % results.length);
          return true;
        }
        return false;
      },
    }),
    [open, loading, results, active, onPick, onClose],
  );

  if (!open) return null;
  return (
    <Menu anchor={anchor ?? null} label="Files" role="listbox" focusFirst={false} align={align} cap={320} onClose={onClose}>
      {failed !== null && <p className={styles.note}>{failed}</p>}
      {failed === null && !loading && results.length === 0 && <p className={styles.note}>No matching files</p>}
      {results.map((path, i) => (
        <button
          key={path}
          type="button"
          role="option"
          aria-selected={i === active}
          className={styles.item}
          ref={(el) => {
            if (el && i === active) el.scrollIntoView?.({ block: 'nearest' });
          }}
          onMouseEnter={() => setActive(i)}
          aria-disabled={unsafeName(path) || undefined}
          title={unsafeName(path) ? 'This name has hidden characters or a quote, so it is not inserted' : undefined}
          onClick={() => !unsafeName(path) && onPick(path)}
        >
          <span className={styles.mono}>{visibleText(path).text}</span>
        </button>
      ))}
    </Menu>
  );
});

/** A name the user cannot read as it is, or that would break the quoting: shown with marks, never inserted. */
function unsafeName(path: string): boolean {
  return visibleText(path).changed || /["\r\n]/.test(path);
}
