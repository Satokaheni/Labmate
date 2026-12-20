// Sending the box's text. The chat is remembered when Send is pressed, so the text goes where it was
// sent even if the user switches chats while the model is checked. A model that does not answer
// keeps the text in the box, with the reason, on that chat only.
import { useState } from 'react';
import type { Api } from '../api/types';
import type { OpenChat } from '../state/model';
import type { Store } from '../state/store';
import { checkNow } from './modelChecks';
import { sendable } from './keys';
import type { Draft } from './useDraft';

/** The chat a notice belongs to. */
export function keyOf(open: OpenChat): string {
  return open.kind === 'chat' ? `chat:${open.id}` : `fresh:${open.token}`;
}

export interface Notice {
  key: string;
  message: string;
}

export function useSend(args: { api: Api; store: Store; draft: Draft; model: string; canSend: boolean; running: boolean }) {
  const { api, store, draft, model, canSend, running } = args;
  const [checking, setChecking] = useState(false);
  const [notice, setNotice] = useState<Notice | null>(null);

  const submit = async () => {
    const el = draft.textRef.current;
    if (!el) return;
    const text = el.value;
    if (!sendable(text)) return;
    const to = store.getState().open;
    if (running) {
      store.queueText(text);
      return;
    }
    if (!canSend || checking) return;
    setChecking(true);
    const result = await checkNow(api, model);
    setChecking(false);
    if (!result.answers) {
      setNotice({ key: keyOf(to), message: result.detail });
      return;
    }
    setNotice(null);
    await store.send(text, to);
  };

  return { submit, checking, notice, setNotice };
}
