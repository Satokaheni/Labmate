// The view's reads from the store. Each hook returns the same object while its part of the state
// is unchanged, so a component re-renders only for what it shows.
import { useMemo, useSyncExternalStore } from 'react';
import type { Bootstrap } from '../bindings/Bootstrap';
import type { ConversationInfo } from '../bindings/ConversationInfo';
import type { Chat } from './types';
import type { FreshChat } from './model';
import { useStore } from './context';
import type { OpenChat } from './store';

export function useSelected<T>(select: (state: ReturnType<ReturnType<typeof useStore>['getState']>) => T): T {
  const store = useStore();
  return useSyncExternalStore(store.subscribe, () => select(store.getState()));
}

export const useBootstrap = (): Bootstrap | null => useSelected((s) => s.bootstrap);
export const useChatList = (): ConversationInfo[] => useSelected((s) => s.list);
export const useOpenChat = (): OpenChat => useSelected((s) => s.open);

/** The kept fresh chats that are not open, newest first. */
export function useFreshChats(): FreshChat[] {
  const fresh = useSelected((s) => s.fresh);
  const open = useOpenChat();
  return useMemo(
    () =>
      Object.values(fresh)
        .filter((f) => !(open.kind === 'fresh' && open.token === f.token))
        .sort((a, b) => b.token - a.token),
    [fresh, open],
  );
}
export const useStartError = (): string | null => useSelected((s) => s.startError);
export const useFolderError = (): string | null => useSelected((s) => s.folderError);
export const useSettingsError = (): string | null => useSelected((s) => s.settingsError);
export const useChat = (id: string): Chat | undefined => useSelected((s) => s.chats[id]);
