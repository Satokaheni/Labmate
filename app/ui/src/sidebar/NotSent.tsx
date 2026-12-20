// New chats the user left with text or an error in them. They are not sent and not lost: a click
// opens one again, and the cross throws it away. Two groups, each shown only when it has something:
// drafts never sent, and chats whose send failed (the failed row carries the error mark).
import { X } from 'lucide-react';
import { useFreshChats } from '../state/hooks';
import { useStore } from '../state/context';
import type { FreshChat } from '../state/model';
import { firstLine } from '../shared/text';
import { StateMark } from './StateMark';

function Group({ title, rows, failed }: { title: string; rows: FreshChat[]; failed: boolean }) {
  const store = useStore();
  if (rows.length === 0) return null;
  return (
    <section className="not-sent">
      <h2 className="not-sent-label">{title}</h2>
      {rows.map((f) => {
        const label = firstLine(f.draft) || 'New chat';
        return (
          <div key={f.token} className="not-sent-row">
            <button type="button" className="chat-item" title={f.draft} onClick={() => store.openFresh(f.token)}>
              <span className="chat-title">{label}</span>
              {failed && <StateMark state="error" />}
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

export function NotSent() {
  const kept = useFreshChats().filter((f) => f.draft.trim() !== '' || f.error !== null);
  return (
    <>
      <Group title="Couldn't be sent" rows={kept.filter((f) => f.error !== null)} failed />
      <Group title="Not sent" rows={kept.filter((f) => f.error === null)} failed={false} />
    </>
  );
}
