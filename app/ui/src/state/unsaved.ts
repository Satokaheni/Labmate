// Which turns the model has no memory of, from what the engine says when a chat is read: the session
// ids in `ConversationView.unsaved`. The engine decides; the view only marks. A turn the read covers
// and the engine no longer lists (a turn from another process that has ended since) loses the mark.
import type { ConversationView } from '../bindings/ConversationView';
import type { Chat } from './types';

export function withUnsaved(chat: Chat, view: Pick<ConversationView, 'events' | 'unsaved'>): Chat {
  const covered = new Set(view.events.map((e) => e.session));
  const unsaved = new Set(view.unsaved);
  let changed = false;
  const turns = chat.turns.map((t) => {
    if (!covered.has(t.session)) return t;
    const saved = unsaved.has(t.session) ? false : t.saved === false ? undefined : t.saved;
    if (saved === t.saved) return t;
    changed = true;
    return { ...t, saved, unsavedBy: saved === false ? ('list' as const) : undefined };
  });
  return changed ? { ...chat, turns } : chat;
}
