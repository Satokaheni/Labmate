// The fresh chat on screen, when a fresh chat is open. Read through the store's own subscription.
import { useSelected } from '../state/hooks';
import type { FreshChat } from '../state/model';

export function useOpenFresh(): FreshChat | undefined {
  return useSelected((s) => {
    return s.open.kind === 'fresh' ? s.fresh[s.open.token] : undefined;
  });
}
