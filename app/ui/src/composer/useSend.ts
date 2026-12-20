// Sending the box's text. The chat is remembered when Send is pressed, so the text goes where it was
// sent even if the user switches chats while the model is checked. A model that does not answer
// keeps the text in the box, with the reason, on that chat only.
import { useState } from 'react';
import type { Api } from '../api/types';
import type { Store } from '../state/store';
import { keyOf } from '../shared/chatKey';
import { runDefaults } from '../state/helpers';
import { checkNow } from './modelChecks';
import { sendable } from './keys';
import type { Draft } from './useDraft';

export interface Notice {
  key: string;
  message: string;
}

export function useSend(args: { api: Api; store: Store; draft: Draft; canSend: boolean; running: boolean }) {
  const { api, store, draft, canSend, running } = args;
  const [checking, setChecking] = useState(false);
  const [notice, setNotice] = useState<Notice | null>(null);

  const submit = async () => {
    const el = draft.textRef.current;
    if (!el) return;
    const text = el.value;
    if (!sendable(text)) return;
    const to = store.getState().open;
    // What the message runs with is fixed here, when Send is pressed, and goes with the text.
    const run = runDefaults(store.getState().bootstrap);
    if (running) {
      store.queueText(text, run);
      return;
    }
    if (!canSend || checking) return;
    setChecking(true);
    const result = await checkNow(api, run.model);
    setChecking(false);
    if (!result.answers) {
      setNotice({ key: keyOf(to), message: result.detail });
      return;
    }
    setNotice(null);
    await store.send(text, to, run);
  };

  return { submit, checking, notice, setNotice };
}
