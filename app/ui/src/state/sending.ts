// Sends: the user's own message, a fresh chat's first message, the queue's next message, and an
// answer to a question. A send that fails gives its text back, so nothing the user typed is lost.
import type { AnswerChoice } from '../bindings/AnswerChoice';
import type { Core } from './core';
import type { OpenChat } from './model';
import type { Loading } from './loading';
import { emptyChat } from './types';
import { errorText, runDefaults } from './helpers';
import { afterRunClosed } from './queue';

export interface Sending {
  send(open: OpenChat, text: string): Promise<void>;
  sendTo(id: string, text: string, user: boolean): Promise<void>;
  answer(callId: string, answer: AnswerChoice): Promise<void>;
}

/** The text and what was queued behind it come back: the draft gets them in order, above what is typed. */
function gather(text: string, queue: string[], draft: string) {
  return afterRunClosed({ queue: [text, ...queue], draft }, undefined);
}

export function createSending(core: Core, loading: Loading): Sending {
  const starting = new Map<number, Promise<string>>();

  /** A send that could not go. `restoreRunning` is the running flag from before the send; undefined keeps the current one. */
  function failChat(id: string, text: string, e: unknown, restoreRunning?: boolean) {
    core.patchChat(id, (c) => {
      const step = gather(text, c.queue, c.draft);
      return { ...c, pending: null, running: restoreRunning ?? c.running, queue: step.queue, draft: step.draft, error: errorText(e) };
    });
  }

  async function sendTo(id: string, text: string, user: boolean): Promise<void> {
    const loaded = core.metaOf(id).loaded;
    // A chat still loading shows the line at once, before the wait.
    if (!loaded) core.patchChat(id, (c) => ({ ...c, pending: text }));
    try {
      if (!loaded) await loading.ensureLoaded(id);
    } catch (e) {
      failChat(id, text, e);
      return;
    }
    if (core.isGone(id)) return;
    const cur = core.state().chats[id] ?? emptyChat(id);
    // A run that started while this waited (a second send, say) takes the text as its next message.
    if (user && cur.running) {
      core.patchChat(id, (c) => ({
        ...c,
        pending: c.pending === text ? null : c.pending,
        queue: [...c.queue, text],
        draft: c.draft.trim() === text.trim() ? '' : c.draft,
      }));
      return;
    }
    const workspace = core.state().list.find((c) => c.id === id)?.workspace ?? '';
    core.patchChat(id, (c) => ({
      ...c,
      pending: text,
      error: null,
      running: true,
      draft: user && c.draft.trim() === text.trim() ? '' : c.draft,
    }));
    try {
      await core.api.sendMessage({ conversation: id, workspace, goal: text, ...runDefaults(core.state().bootstrap) }, core.onEvents(null));
    } catch (e) {
      failChat(id, text, e, cur.running);
    }
  }

  /** A fresh chat's start failed: its text and the sends queued behind it come back to that fresh chat. */
  function failFresh(token: number, text: string, e: unknown) {
    core.patchFresh(token, (f) => {
      const step = gather(text, f.queue, f.draft);
      return { ...f, pending: null, queue: [], draft: step.draft, error: errorText(e) };
    });
  }

  async function sendFresh(token: number, text: string): Promise<void> {
    if (starting.has(token)) {
      // The first send's start decides what happens to this one: it waits in the fresh chat's queue.
      core.patchFresh(token, (f) => ({ ...f, queue: [...f.queue, text] }));
      return;
    }
    const entry = core.state().fresh[token];
    if (!entry) return;
    core.patchFresh(token, (f) => ({ ...f, pending: text, draft: '', error: null }));
    const start = core.api
      .sendMessage({ conversation: null, workspace: entry.workspace, goal: text, ...runDefaults(core.state().bootstrap) }, core.onEvents(token))
      .then((started) => {
        loading.adopt(token, started.conversation);
        return started.conversation;
      });
    starting.set(token, start);
    try {
      await start;
    } catch (e) {
      failFresh(token, text, e);
    } finally {
      starting.delete(token);
    }
  }

  return {
    async send(open, text) {
      if (open.kind === 'chat') return sendTo(open.id, text, true);
      return sendFresh(open.token, text);
    },
    sendTo,
    async answer(callId, answer) {
      const open = core.state().open;
      if (open.kind !== 'chat') return;
      const card = (core.state().chats[open.id] ?? emptyChat(open.id)).approval;
      if (!card || card.callId !== callId) {
        core.patchChat(open.id, (c) => ({ ...c, error: 'That question is no longer open.' }));
        return;
      }
      try {
        await core.api.answerApproval(open.id, callId, card.command, answer);
      } catch (e) {
        core.patchChat(open.id, (c) => ({ ...c, error: errorText(e) }));
      }
    },
  };
}
