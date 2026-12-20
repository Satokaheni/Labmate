// One line for a screen reader, always in the page: it says "Waiting for your approval", "Done",
// "Stopped", "Blocked" or "Model error" when a run needs an answer or ends. For the open chat it says
// just that; for another chat its title goes in front. Each thing is said once, when it happens: a
// chat that is only read from the list says nothing.
import { useEffect, useRef, useState } from 'react';
import { useStore } from '../state/context';
import { useSelected } from '../state/hooks';
import { endHead } from '../chat/format';

const SEP = '\u0001';

/** Per chat: `run`, `wait:<call>` or `end:<status>:<turn>`, as lines of `id SEP state`. */
function signature(chats: ReturnType<ReturnType<typeof useStore>['getState']>['chats']): string {
  const out: string[] = [];
  for (const [id, c] of Object.entries(chats)) {
    const last = c.turns.at(-1);
    const state = last?.end ? `end:${last.end.status}:${last.turn}` : c.running ? (c.approval ? `wait:${c.approval.callId}` : 'run') : '';
    if (state !== '') out.push(`${id}${SEP}${state}`);
  }
  return out.join('\n');
}

export function StatusLine() {
  const store = useStore();
  const sig = useSelected((s) => signature(s.chats));
  const prev = useRef<Map<string, string> | null>(null);
  const [text, setText] = useState('');

  useEffect(() => {
    const now = new Map(sig === '' ? [] : sig.split('\n').map((l) => l.split(SEP) as [string, string]));
    const before = prev.current;
    prev.current = now;
    if (before === null) return;
    const s = store.getState();
    for (const [id, state] of now) {
      const was = before.get(id);
      if (was === state) continue;
      const word = state.startsWith('wait:') ? 'Waiting for your approval' : state.startsWith('end:') && was !== undefined ? endHead(state.split(':')[1]) : null;
      if (word === null) continue;
      const mine = s.open.kind === 'chat' && s.open.id === id;
      const title = s.list.find((c) => c.id === id)?.title ?? '';
      setText(mine || title === '' ? word : `${title}: ${word}`);
    }
  }, [sig, store]);

  return (
    <p role="status" className="sr-only">
      {text}
    </p>
  );
}
