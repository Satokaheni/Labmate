// The title, edited in place. Enter saves, Esc cancels, leaving the field saves; an empty name keeps the
// old one, and a name the engine refuses is reported and stays in the field to fix.
import { focusBoxSoon } from '../shared/focusBox';
import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { useStore } from '../state/context';
import { errorText } from '../state/helpers';

interface Props {
  id: string;
  title: string;
  /** A name the engine refused earlier for this chat: the field starts with it. */
  initial?: string;
  onDone: () => void;
  onError: (message: string, name: string) => void;
}

export function RenameField({ id, title, initial, onDone, onError }: Props) {
  const store = useStore();
  const [value, setValue] = useState(initial ?? title);
  // Set once the field is finished, so the blur that follows Enter or Esc does nothing.
  const finished = useRef(false);
  const field = useRef<HTMLInputElement>(null);

  useEffect(() => {
    field.current?.focus();
    field.current?.select();
  }, []);

  // The name the engine last refused: leaving the field does not send it again.
  const refused = useRef<string | null>(null);

  const save = async (leaving = false) => {
    if (finished.current) return;
    const name = value.trim();
    if (leaving && name === refused.current) return;
    if (name === '' || name === title) {
      finished.current = true;
      onDone();
      focusBoxSoon();
      return;
    }
    finished.current = true;
    try {
      await store.rename(id, name);
      onDone();
      focusBoxSoon();
    } catch (e) {
      // Refused: the typed name stays in the field, and the reason shows with the header.
      finished.current = false;
      refused.current = name;
      onError(errorText(e), name);
    }
  };

  // Leaving the chat (another chat, or a new one) ends the rename the same way leaving the field does.
  const saveLater = useRef(save);
  useLayoutEffect(() => {
    saveLater.current = save;
  });
  // A real unmount (the chat is left) saves the name. React's StrictMode unmounts and remounts once in
  // development, so the save waits a microtask and does nothing when the field is back.
  const here = useRef(false);
  useEffect(() => {
    here.current = true;
    return () => {
      here.current = false;
      queueMicrotask(() => {
        if (!here.current) void saveLater.current(true);
      });
    };
  }, []);

  return (
    <input
      ref={field}
      className="rename-field"
      aria-label="Chat title"
      value={value}
      onChange={(e) => setValue(e.target.value)}
      onKeyDown={(e) => {
        // While an input method is composing, Enter ends the composition and does not save.
        if (e.nativeEvent.isComposing) return;
        if (e.key === 'Enter') void save();
        if (e.key === 'Escape') {
          // Handled here: the window's Esc does not count it toward a stop.
          e.preventDefault();
          finished.current = true;
          onDone();
          focusBoxSoon();
        }
      }}
      onBlur={() => void save(true)}
    />
  );
}
