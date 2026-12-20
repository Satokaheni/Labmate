// New chats the user left with text or an error in them. They are not sent and not lost: a click
// opens one again, and the cross throws it away.
import { X } from 'lucide-react';
import { useFreshChats } from '../state/hooks';
import { useStore } from '../state/context';

const firstLine = (text: string): string => text.split('\n')[0].trim();

export function NotSent() {
  const store = useStore();
  const kept = useFreshChats().filter((f) => f.draft.trim() !== '' || f.error !== null);
  if (kept.length === 0) return null;
  return (
    <section className="not-sent">
      <h2 className="not-sent-label">{kept.some((f) => f.error !== null) ? "Couldn't be sent" : 'Not sent'}</h2>
      {kept.map((f) => {
        const label = firstLine(f.draft) || 'New chat';
        return (
          <div key={f.token} className="not-sent-row">
            <button type="button" className="chat-item" title={f.draft} onClick={() => store.openFresh(f.token)}>
              <span className="chat-title">{label}</span>
            </button>
            <button
              type="button"
              className="discard"
              aria-label={`Discard "${label}"`}
              disabled={f.pending !== null}
              onClick={() => store.discardFresh(f.token)}
            >
              <X size={12} aria-hidden="true" />
            </button>
          </div>
        );
      })}
    </section>
  );
}
