// Sending the box's text. A run takes it as its next message. Otherwise the model is checked first:
// a model that does not answer keeps the text in the box, with the reason, and sends nothing.
import { useRef, useState } from 'react';
import type { Api } from '../api/types';
import type { Store } from '../state/store';
import { checkNow } from './modelChecks';
import { sendable } from './keys';
import type { Draft } from './useDraft';

export interface Notice {
  message: string;
}

export function useSend(args: { api: Api; store: Store; draft: Draft; model: string; canSend: boolean; running: boolean }) {
  const { api, store, draft, model, canSend, running } = args;
  const [checking, setChecking] = useState(false);
  const [notice, setNotice] = useState<Notice | null>(null);
  const lastSent = useRef<string | null>(null);

  const submit = async () => {
    const el = draft.textRef.current;
    if (!el) return;
    const text = el.value;
    if (!sendable(text)) return;
    if (running) {
      draft.clear();
      lastSent.current = text;
      store.queueText(text);
      return;
    }
    if (!canSend || checking) return;
    setChecking(true);
    const result = await checkNow(api, model);
    setChecking(false);
    if (!result.answers) {
      setNotice({ message: result.detail });
      return;
    }
    setNotice(null);
    lastSent.current = text;
    draft.clear();
    store.setDraft('');
    await store.send(text);
  };

  return { submit, checking, notice, setNotice, lastSent };
}
