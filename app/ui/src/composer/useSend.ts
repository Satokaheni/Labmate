// Sending the box's text. The chat is remembered when Send is pressed, so the text goes where it was
// sent even if the user switches chats while the model is checked. The check belongs to that chat:
// another chat can send meanwhile, and a model that does not answer is that chat's error, with
// Retry, and the text stays in its box.
import { useState } from 'react';
import type { Api } from '../api/types';
import { keyOf } from '../shared/chatKey';
import { runDefaults } from '../state/helpers';
import type { Store } from '../state/store';
import { checkNow } from './modelChecks';
import { sendable } from './keys';
import type { Draft } from './useDraft';

export function useSend(args: { api: Api; store: Store; draft: Draft; canSend: boolean; running: boolean; key: string }) {
  const { api, store, draft, canSend, running, key } = args;
  // The chats whose model check is going now.
  const [checkingKeys, setChecking] = useState<string[]>([]);
  const checking = checkingKeys.includes(key);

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
    const at = keyOf(to);
    if (!canSend || checking) return;
    setChecking((keys) => [...keys, at]);
    const result = await checkNow(api, run.model);
    setChecking((keys) => keys.filter((k) => k !== at));
    if (!result.answers) {
      store.failSend(to, result.detail);
      return;
    }
    await store.send(text, to, run);
  };

  return { submit, checking };
}
