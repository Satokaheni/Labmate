// The open chat's folder, for the view. A primitive, so the view re-renders only when it changes.
import { useSyncExternalStore } from 'react';
import { useStore } from '../state/context';
import { openFolder } from './openFolder';

export function useOpenFolder(): string | undefined {
  const store = useStore();
  return useSyncExternalStore(store.subscribe, () => openFolder(store.getState()));
}
