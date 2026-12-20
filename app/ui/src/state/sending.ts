// Sends: the user's own message, a fresh chat's first message, the queue's next message, and an
// answer to a question. A send that fails gives its text back, so nothing the user typed is lost.
import type { AnswerChoice } from '../bindings/AnswerChoice';
import type { Core } from './core';
import type { OpenChat } from './model';
import type { Loading } from './loading';
import { emptyChat, type Approval, type Queued, type RunSettings } from './types';
import { errorText } from './helpers';
import { gatherText } from './queue';

export interface Sending {
  send(open: OpenChat, text: string, run: RunSettings): Promise<void>;
  /** `run` is what the text was sent with when Send was pressed; it goes to the engine as it is. */
  sendTo(id: string, text: string, user: boolean, run: RunSettings): Promise<void>;
  answer(question: Approval, choice: AnswerChoice): Promise<boolean>;
}

/** The text and what was queued behind it come back: the draft gets them in order, above what is typed. */
function gather(text: string, queue: Queued[], draft: string): string {
  return gatherText([text, ...queue.map((q) => q.text)], draft);
}

/**
 * Takes the text just sent out of a draft that moved on while the model was checked: what was typed
 * after it stays, and so does text gathered in front of it (a queue that came back, a failed send).
 * The text must stand on its own: at the start or after a blank line, and before a space or the end.
 */
function withoutText(draft: string, text: string): string {
  const sent = text.trim();
  if (draft.trim() === sent) return '';
  for (let at = draft.indexOf(sent); sent !== '' && at >= 0; at = draft.indexOf(sent, at + 1)) {
    const before = draft.slice(0, at);
    const after = draft.slice(at + sent.length);
    if (!(before.trim() === '' || before.endsWith('\n\n')) || !(after === '' || /^\s/.test(after))) continue;
    // The user may still be typing: the end stays as it is, and only what parts the two texts goes.
    const rest = after.replace(/^(?:[ \t]*\n)+|^[ \t]/, '');
    return [before.trimEnd(), rest].filter((part) => part !== '').join('\n\n');
  }
  return draft;
}

export function createSending(core: Core, loading: Loading): Sending {
  const starting = new Map<number, Promise<string>>();
  const answering = new WeakSet<Approval>();

  /** A send that could not go. `restoreRunning` is the running flag from before the send; undefined keeps the current one. */
  function failChat(id: string, text: string, e: unknown, restoreRunning?: boolean) {
    core.patchChat(id, (c) => {
      return { ...c, pending: null, running: restoreRunning ?? c.running, queue: [], draft: gather(text, c.queue, c.draft), error: errorText(e), retry: true };
    });
  }

  async function sendTo(id: string, text: string, user: boolean, run: RunSettings): Promise<void> {
    const loaded = core.metaOf(id).loaded;
    // A chat still loading shows the line at once, before the wait.
    // A second message to a chat still loading waits behind the first, so a failed read gives them back in order.
    if (!loaded && user && core.state().chats[id]?.pending != null) {
      core.patchChat(id, (c) => ({ ...c, queue: [...c.queue, { text, run }], draft: withoutText(c.draft, text) }));
      return;
    }
    // The text is sent, so the draft that holds the same text goes (a box that writes its draft first leaves it there).
    if (!loaded) core.patchChat(id, (c) => ({ ...c, pending: text, draft: user ? withoutText(c.draft, text) : c.draft }));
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
        queue: [...c.queue, { text, run }],
        draft: withoutText(c.draft, text),
      }));
      return;
    }
    const workspace = core.state().list.find((c) => c.id === id)?.workspace ?? '';
    core.patchChat(id, (c) => ({
      ...c,
      pending: text,
      error: null,
      retry: false,
      running: true,
      draft: user ? withoutText(c.draft, text) : c.draft,
    }));
    try {
      await core.api.sendMessage({ conversation: id, workspace, goal: text, ...run }, core.onEvents(null));
    } catch (e) {
      failChat(id, text, e, cur.running);
    }
  }

  /** A fresh chat's start failed: its text and the sends queued behind it come back to that fresh chat. */
  function failFresh(token: number, text: string, e: unknown) {
    core.patchFresh(token, (f) => {
      return { ...f, pending: null, queue: [], draft: gather(text, f.queue, f.draft), error: errorText(e), retry: true };
    });
  }

  async function sendFresh(token: number, text: string, run: RunSettings): Promise<void> {
    if (starting.has(token)) {
      // The first send's start decides what happens to this one: it waits in the fresh chat's queue.
      core.patchFresh(token, (f) => ({ ...f, queue: [...f.queue, { text, run }], draft: withoutText(f.draft, text) }));
      return;
    }
    const entry = core.state().fresh[token];
    if (!entry) return;
    core.patchFresh(token, (f) => ({ ...f, pending: text, draft: withoutText(f.draft, text), error: null, retry: false }));
    const start = core.api
      .sendMessage({ conversation: null, workspace: entry.workspace, goal: text, ...run }, core.onEvents(token))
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
    async send(open, text, run) {
      if (open.kind === 'chat') return sendTo(open.id, text, true, run);
      return sendFresh(open.token, text, run);
    },
    sendTo,
    async answer(question, choice) {
      const open = core.state().open;
      if (open.kind !== 'chat') return false;
      // Only the question as it is shown now, and once: a click meant for an earlier question (the same
      // id and command, say) or a second click must not approve the next one.
      const card = core.state().chats[open.id]?.approval;
      if (card !== question || answering.has(question)) return false;
      answering.add(question);
      try {
        await core.api.answerApproval(open.id, question.callId, question.command, choice);
        return true;
      } catch (e) {
        answering.delete(question);
        core.patchChat(open.id, (c) => ({ ...c, error: errorText(e), retry: false }));
        return false;
      }
    },
  };
}
