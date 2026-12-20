// Reads a chat into the store and keeps its live events in order: the stored events come first
// (from the engine's view), then the live ones, and a live event never lands before the view.
import type { UiEnvelope } from '../bindings/UiEnvelope';
import type { Core, Item } from './core';
import { newMeta } from './core';
import { errorText, freshEvents } from './helpers';
import { afterRunClosed } from './queue';
import { apply } from './reducer';
import { emptyChat, type Queued } from './types';
import { settleChat } from './steps';
import { withUnsaved } from './unsaved';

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
  /** Reads an idle chat again when the list says it has more turns than it shows, or it shows a turn that may have ended since. */
  refreshIfStale(id: string): Promise<void>;
}

/** Text still being written: it has no seq, so it cannot be told apart from what a read already holds. */
const isStreamed = (e: UiEnvelope) => e.event.type.endsWith('_delta') || e.event.type === 'call_drafted';

export function createLoading(core: Core, sendQueued: (id: string, item: Queued) => void): Loading {
  const { api } = core;
  const wanted = new Set<string>();
  const attachGen = new Map<string, number>();
  let nextGen = 1;

  /** `keepLine`: the line of a message still waiting, which old turns in these events must not clear. */
  function applyEvents(id: string, envelopes: UiEnvelope[], keepLine: string | null = null) {
    if (core.isGone(id)) return;
    const m = core.metaOf(id);
    const events = freshEvents(m.seen, envelopes).filter((e) => {
      if (e.event.type === 'model_call') m.streamHold = false;
      return !(m.streamHold && isStreamed(e));
    });
    if (events.length === 0) return;
    const before = core.state();
    let chat = apply(before.chats[id] ?? emptyChat(id), events);
    if (keepLine !== null) chat = { ...chat, pending: keepLine };
    const close = [...events].reverse().find((e) => e.event.type === 'run_closed');
    let next: Queued | null = null;
    if (close) {
      const open = before.open.kind === 'chat' && before.open.id === id;
      const turn = chat.turns.find((t) => t.session === close.session && t.turn === close.turn);
      chat = { ...chat, unread: chat.unread || !open };
      // Only the latest turn, with nothing newer pending, ends the run; an older close moves nothing.
      if (!chat.running) {
        // A turn the model has no memory of counts as any ending but `done`: what is queued behind it goes back to the draft.
        const step = afterRunClosed(chat, turn?.saved === false ? undefined : turn?.end?.status);
        chat = { ...chat, queue: step.queue, draft: step.draft };
        next = step.send;
        // The run is over: an attach to it is not kept, so a later reload does not attach to the next run by mistake.
        attachGen.delete(id);
        wanted.delete(id);
      }
      void core.refreshList();
    }
    const now = core.state();
    core.set({ ...now, chats: { ...now.chats, [id]: chat } });
    if (next !== null) sendQueued(id, next);
  }

  /** A fresh chat takes the id its send was given. Its chat is kept whether or not it is still open. */
  function adopt(token: number, id: string) {
    // An answer to a start can arrive after its chat was deleted: nothing comes back.
    if (core.isGone(id)) return;
    const s = core.state();
    core.adopted.set(token, id);
    const existing = s.chats[id];
    const sent = s.fresh[token]?.pending ?? null;
    const isOpen = s.open.kind === 'fresh' && s.open.token === token;
    // Nothing typed while the chat started is lost: the draft, and the sends queued behind the first, move with it.
    const f = s.fresh[token];
    if (existing && !f) return;
    core.metaOf(id).loaded = true;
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
      // An attach that was dropped meanwhile (a reload, a closed run) is not heard from again, so what it
      // left in the batch is dropped too: half of a replay would reset a turn and leave it empty.
      const current = run.filter((it) => it.attach === undefined || attachGen.get(id) === it.attach);
      if (current.length === 0) continue;
      run.splice(0, run.length, ...current);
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
        core.patchChat(id, (c) => ({ ...c, blockedReason: view.blocked_reason, error: null, retry: false }));
        // Old turns in the view are not the answer to a message that waits for this read: its line stays.
        const before = core.state().chats[id];
        const waitingLine = before && !before.running ? before.pending : null;
        applyEvents(id, view.events, waitingLine);
        core.patchChat(id, (c) => withUnsaved(c, view));
        if (m.ownRun) m.streamHold = true;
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
        core.patchChat(id, (c) => ({ ...c, error: errorText(e), retry: false }));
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
        if (attachGen.get(id) === gen) events.forEach((envelope) => core.push({ envelope, token: null, attach: gen }));
      });
    } catch {
      // The engine refused the attach: the run is not live, so the card and the running flag go, and
      // any queued text is gathered into the draft. The chat is read again, so a run that simply
      // finished before the attach shows as finished, with no error.
      // A refusal that arrives after the run closed, or after a newer attach, is no news about the live run.
      if (attachGen.get(id) !== gen) return;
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

  const rereading = new Map<string, Promise<void>>();

  /** The chat is idle and the list knows turns it does not show, or it shows a turn that was cut off. */
  function isStale(id: string): boolean {
    const s = core.state();
    const chat = s.chats[id];
    const listed = s.list.find((c) => c.id === id);
    if (!chat || !listed || chat.running || chat.pending !== null || !core.metaOf(id).loaded) return false;
    const shown = chat.turns.reduce((n, t) => Math.max(n, t.turn), 0);
    return listed.turns > shown || chat.turns.some((t) => t.saved === false);
  }

  function refreshIfStale(id: string): Promise<void> {
    const going = rereading.get(id);
    if (going) return going;
    if (core.isGone(id) || !isStale(id)) return Promise.resolve();
    const read = (async () => {
      try {
        const view = await api.openConversation(id);
        if (core.isGone(id) || core.state().chats[id]?.running) return;
        // What was seen is dropped, so only new sessions and new events are added; the draft, the queue
        // and the scroll position are not touched.
        applyEvents(id, view.events);
        // Nothing runs here: a call left open by another process is settled, as after a first read.
        core.patchChat(id, (c) => settleChat(withUnsaved({ ...c, blockedReason: view.blocked_reason }, view)));
      } catch {
        // The chat shows what it had; the next open or list read tries again.
      } finally {
        rereading.delete(id);
      }
    })();
    rereading.set(id, read);
    return read;
  }

  return {
    refreshIfStale,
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
      Object.assign(m, newMeta(), { ownRun: !attachGen.has(id) });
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
