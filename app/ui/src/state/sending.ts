// Sends: the user's own message, a fresh chat's first message, the queue's next message, and an
// answer to a question. A send that fails gives its text back, so nothing the user typed is lost.
import type { AnswerChoice } from '../bindings/AnswerChoice';
import type { Core } from './core';
import type { FreshOpen, OpenChat } from './model';
import type { Loading } from './loading';
import { emptyChat } from './types';
import { errorText, restoreDraft, runDefaults } from './helpers';
import { afterRunClosed } from './queue';

export interface Sending {
  send(open: OpenChat, text: string): Promise<void>;
  sendTo(id: string, text: string, user: boolean): Promise<void>;
  answer(callId: string, answer: AnswerChoice): Promise<void>;
}

export function createSending(core: Core, loading: Loading): Sending {
  const starting = new Map<number, Promise<string>>();

  function failChat(id: string, text: string, e: unknown, user: boolean, wasRunning: boolean) {
    core.patchChat(id, (c) => {
      if (!user) {
        // A queued message that could not go: the queue is gathered into the draft, as any other ending.
        const step = afterRunClosed({ queue: [text, ...c.queue], draft: c.draft }, undefined);
        return { ...c, pending: null, running: wasRunning, queue: step.queue, draft: step.draft, error: errorText(e) };
      }
      return { ...c, pending: null, running: wasRunning, draft: restoreDraft(text, c.draft), error: errorText(e) };
    });
  }

  async function sendTo(id: string, text: string, user: boolean): Promise<void> {
    const wasRunning = (core.state().chats[id] ?? emptyChat(id)).running;
    try {
      // A loaded chat sends at once; a chat still loading waits for its stored events first.
      if (!core.metaOf(id).loaded) await loading.ensureLoaded(id);
    } catch (e) {
      failChat(id, text, e, user, wasRunning);
      return;
    }
    if (core.isGone(id)) return;
    const workspace = core.state().list.find((c) => c.id === id)?.workspace ?? '';
    core.patchChat(id, (c) => ({ ...c, pending: text, error: null, running: true, draft: user ? '' : c.draft }));
    try {
      await core.api.sendMessage({ conversation: id, workspace, goal: text, ...runDefaults(core.state().bootstrap) }, core.onEvents(null));
    } catch (e) {
      failChat(id, text, e, user, wasRunning);
    }
  }

  /** A fresh chat's send failed: the text goes back into the fresh chat that is open, or into a new one. */
  function failFresh(token: number, text: string, e: unknown) {
    const open = core.state().open;
    if (open.kind === 'fresh' && open.token === token) {
      core.setFresh(token, (f) => ({ ...f, pending: null, draft: restoreDraft(text, f.draft), error: errorText(e) }));
      return;
    }
    // The user had gone to another chat: the text is not lost, it comes back in a new fresh chat.
    const workspace = core.fresh.get(token)?.workspace ?? '';
    const reopened: FreshOpen = { kind: 'fresh', token: core.newToken(), workspace, draft: text, pending: null, error: errorText(e) };
    core.set({ ...core.state(), open: reopened });
  }

  async function sendFresh(token: number, text: string): Promise<void> {
    const first = starting.get(token);
    if (first) {
      // A send while the chat is starting waits for its id. A run that is already going takes it in the queue.
      const id = await first.catch(() => null);
      if (id === null) {
        failFresh(token, text, new Error('The chat could not be started.'));
      } else if (core.state().chats[id]?.running) {
        core.patchChat(id, (c) => ({ ...c, queue: [...c.queue, text] }));
      } else {
        await sendTo(id, text, true);
      }
      return;
    }
    const open = core.state().open;
    if (open.kind !== 'fresh' || open.token !== token) return;
    core.fresh.set(token, { workspace: open.workspace, text });
    core.setFresh(token, (f) => ({ ...f, pending: text, draft: '', error: null }));
    const start = core.api
      .sendMessage({ conversation: null, workspace: open.workspace, goal: text, ...runDefaults(core.state().bootstrap) }, core.onEvents(token))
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
