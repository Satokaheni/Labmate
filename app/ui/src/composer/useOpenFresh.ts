// The fresh chat on screen, when a fresh chat is open. Read through the store's own subscription.
import { useSyncExternalStore } from 'react';
import { useStore } from '../state/context';
import type { FreshChat } from '../state/model';

export function useOpenFresh(): FreshChat | undefined {
  const store = useStore();
  return useSyncExternalStore(store.subscribe, () => {
    const s = store.getState();
    return s.open.kind === 'fresh' ? s.fresh[s.open.token] : undefined;
  });
}
