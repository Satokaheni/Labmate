// ⌘N on macOS, Ctrl+N elsewhere: a new chat. The handler is read from a ref, so the listener is set once.
import { useEffect, useRef } from 'react';

export const isMacPlatform = (): boolean => document.documentElement.dataset.platform === 'macos';

export function useNewChatShortcut(onNew: () => void): void {
  const ref = useRef(onNew);
  useEffect(() => {
    ref.current = onNew;
  });
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const mod = isMacPlatform() ? e.metaKey : e.ctrlKey;
      if (!mod || e.shiftKey || e.altKey || e.key.toLowerCase() !== 'n') return;
      // A dialog is asking something: a new chat waits until it is answered.
      if (document.querySelector('dialog[open]')) return;
      e.preventDefault();
      ref.current();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);
}
