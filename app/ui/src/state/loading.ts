// Reads a chat into the store and keeps its live events in order: the stored events come first
// (from the engine's view), then the live ones, and a live event never lands before the view.
import type { UiEnvelope } from '../bindings/UiEnvelope';
import type { Core, Item } from './core';
import { newMeta } from './core';
import { errorText, freshEvents } from './helpers';
import { afterRunClosed } from './queue';
import { apply } from './reducer';
import { emptyChat } from './types';
import { settleChat } from './steps';

export interface Loading {
  applyEvents(id: string, envelopes: UiEnvelope[]): void;
  deliver(items: Item[]): void;
  ensureLoaded(id: string): Promise<void>;
  /** Loads the chat, then attaches to its run if the run was live when the app started. */
  ensureLive(id: string): Promise<void>;
  /** A running chat that was live at start is attached to once its stored events are in. */
  wantAttach(id: string): void;
  /** Reads the chat again from scratch; a live one is re-attached, which replays its turn. */
  reload(id: string): void;
  forget(id: string): void;
  adopt(token: number, id: string): void;
}

export function createLoading(core: Core, sendQueued: (id: string, text: string) => void): Loading {
  const { api } = core;
  const wanted = new Set<string>();
  const attachGen = new Map<string, number>();
  let nextGen = 1;

  function applyEvents(id: string, envelopes: UiEnvelope[]) {
    if (core.isGone(id)) return;
    const events = freshEvents(core.metaOf(id).seen, envelopes);
    if (events.length === 0) return;
    const before = core.state();
    let chat = apply(before.chats[id] ?? emptyChat(id), events);
    const close = [...events].reverse().find((e) => e.event.type === 'run_closed');
    let next: string | null = null;
    if (close) {
      const open = before.open.kind === 'chat' && before.open.id === id;
      const turn = chat.turns.find((t) => t.session === close.session && t.turn === close.turn);
      chat = { ...chat, unread: chat.unread || !open };
      // Only the latest turn, with nothing newer pending, ends the run; an older close moves nothing.
      if (!chat.running) {
        const step = afterRunClosed(chat, turn?.end?.status);
        chat = { ...chat, queue: step.queue, draft: step.draft };
        next = step.send;
      }
      void core.refreshList();
    }
    const now = core.state();
    core.set({ ...now, chats: { ...now.chats, [id]: chat } });
    if (next !== null) sendQueued(id, next);
  }

  /** A fresh chat takes the id its send was given. Its chat is kept whether or not it is still open. */
  function adopt(token: number, id: string) {
    const m = core.metaOf(id);
    m.loaded = true;
    const s = core.state();
    const existing = s.chats[id];
    const sent = s.fresh[token]?.pending ?? null;
    const isOpen = s.open.kind === 'fresh' && s.open.token === token;
    // Nothing typed while the chat started is lost: the draft, and the sends queued behind the first, move with it.
    const f = s.fresh[token];
    if (existing && !f) return;
    const chats = existing ? s.chats : { ...s.chats, [id]: { ...emptyChat(id), running: true, pending: sent, draft: f?.draft ?? '', queue: f?.queue ?? [] } };
    // The fresh chat is now a chat: it goes from the fresh list, and open follows only if it was open.
    const fresh = { ...s.fresh };
    delete fresh[token];
    core.set({ ...s, chats, fresh, open: isOpen ? { kind: 'chat', id } : s.open });
    if (!existing) void core.refreshList();
  }

  function deliver(items: Item[]) {
    let i = 0;
    while (i < items.length) {
      const id = items[i].envelope.conversation;
      const run: Item[] = [];
      while (i < items.length && items[i].envelope.conversation === id) run.push(items[i++]);
      if (core.isGone(id)) continue;
      const token = run.find((it) => it.token !== null)?.token ?? null;
      if (token !== null) adopt(token, id);
      const m = core.metaOf(id);
      if (m.loaded) {
        applyEvents(id, run.map((it) => it.envelope));
      } else {
        m.buffer ??= [];
        m.buffer.push(...run);
        // A load that is not running, or that failed, is tried again on each new event, so nothing waits for a click.
        void ensureLoaded(id).catch(() => undefined);
      }
    }
  }

  function ensureLoaded(id: string): Promise<void> {
    const m = core.metaOf(id);
    if (m.loaded) return Promise.resolve();
    if (m.loading) return m.loading;
    m.buffer ??= [];
    const load = (async () => {
      try {
        const view = await api.openConversation(id);
        if (core.isGone(id)) return;
        core.patchChat(id, (c) => ({ ...c, blockedReason: view.blocked_reason, error: null }));
        applyEvents(id, view.events);
        const waiting = m.buffer ?? [];
        m.loaded = true;
        m.buffer = null;
        m.loading = null;
        applyEvents(id, waiting.map((it) => it.envelope));
        // A chat that is not running has no turn still going: its open calls are settled now.
        core.patchChat(id, (c) => (c.running ? c : settleChat(c)));
      } catch (e) {
        // The buffer stays, so live events keep waiting for the next try, and the next call tries again.
        m.loading = null;
        core.patchChat(id, (c) => ({ ...c, error: errorText(e) }));
        throw e;
      }
    })();
    m.loading = load;
    return load;
  }

  async function attach(id: string) {
    const gen = nextGen++;
    attachGen.set(id, gen);
    // Taken here, so a second load that finishes meanwhile does not attach again.
    wanted.delete(id);
    try {
      await api.attachRun(id, (events) => {
        if (attachGen.get(id) === gen) events.forEach((envelope) => core.push({ envelope, token: null }));
      });
    } catch {
      // The engine refused the attach: the run is not live, so the card and the running flag go, and
      // any queued text is gathered into the draft. The chat is read again, so a run that simply
      // finished before the attach shows as finished, with no error.
      attachGen.delete(id);
      core.patchChat(id, (c) => {
        const step = afterRunClosed({ queue: c.queue, draft: c.draft }, undefined);
        return { ...c, running: false, approval: undefined, queue: step.queue, draft: step.draft };
      });
      const m = core.metaOf(id);
      m.loaded = false;
      await ensureLoaded(id).catch(() => undefined);
    }
  }

  return {
    applyEvents,
    deliver,
    ensureLoaded,
    async ensureLive(id) {
      await ensureLoaded(id);
      if (wanted.has(id)) await attach(id);
    },
    wantAttach(id) {
      wanted.add(id);
    },
    reload(id) {
      const m = core.metaOf(id);
      Object.assign(m, newMeta());
      if (attachGen.has(id)) {
        attachGen.delete(id);
        wanted.add(id);
      }
    },
    forget(id) {
      wanted.delete(id);
      attachGen.delete(id);
    },
    adopt,
  };
}
