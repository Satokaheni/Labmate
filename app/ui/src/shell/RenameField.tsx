// The title, edited in place. Enter saves, Esc cancels, leaving the field saves; an empty name keeps the
// old one, and a name the engine refuses is reported and not kept.
import { useEffect, useRef, useState } from 'react';
import { useStore } from '../state/context';
import { errorText } from '../state/helpers';

interface Props {
  id: string;
  title: string;
  onDone: () => void;
  onError: (message: string) => void;
}

export function RenameField({ id, title, onDone, onError }: Props) {
  const store = useStore();
  const [value, setValue] = useState(title);
  // Set once the field is finished, so the blur that follows Enter or Esc does nothing.
  const finished = useRef(false);
  const field = useRef<HTMLInputElement>(null);

  useEffect(() => {
    field.current?.focus();
    field.current?.select();
  }, []);

  const save = async () => {
    if (finished.current) return;
    finished.current = true;
    const name = value.trim();
    if (name === '' || name === title) {
      onDone();
      return;
    }
    try {
      await store.rename(id, name);
    } catch (e) {
      onError(errorText(e));
    }
    onDone();
  };

  return (
    <input
      ref={field}
      className="rename-field"
      aria-label="Chat title"
      value={value}
      onChange={(e) => setValue(e.target.value)}
      onKeyDown={(e) => {
        if (e.key === 'Enter') void save();
        if (e.key === 'Escape') {
          finished.current = true;
          onDone();
        }
      }}
      onBlur={() => void save()}
    />
  );
}
