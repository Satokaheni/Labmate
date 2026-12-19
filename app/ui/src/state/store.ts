// The one store: every chat, the open chat, the list, and the settings. The engine's events come
// in through `createBatcher`, once a frame, and land in the chat they name. A chat's stored events
// are applied once (a replay of the same seq is skipped); its live events wait while it loads.
import type { Api, OnEvents } from '../api/types';
import type { AnswerChoice } from '../bindings/AnswerChoice';
import type { Bootstrap } from '../bindings/Bootstrap';
import type { ConversationInfo } from '../bindings/ConversationInfo';
import type { Settings } from '../bindings/Settings';
import type { UiEnvelope } from '../bindings/UiEnvelope';
import { createBatcher } from './batcher';
import { afterRunClosed } from './queue';
import { errorText, findLast, freshEvents, restoreDraft, runDefaults } from './helpers';
import { apply } from './reducer';
import { emptyChat, type Chat } from './types';

export type OpenChat =
  | { kind: 'chat'; id: string }
  | { kind: 'fresh'; token: number; workspace: string; draft: string; pending: string | null; error: string | null };

export interface StoreState {
  bootstrap: Bootstrap | null;
  list: ConversationInfo[];
  chats: Record<string, Chat>;
  open: OpenChat;
}

export interface Store {
  getState(): StoreState;
  subscribe(listener: () => void): () => void;
  start(): Promise<void>;
  openChat(id: string): void;
  newChat(workspace?: string): void;
  send(text: string): Promise<void>;
  stop(): Promise<void>;
  answer(callId: string, answer: AnswerChoice): Promise<void>;
  setDraft(text: string): void;
  queueText(text: string): void;
  removeQueued(index: number): void;
  rename(id: string, title: string): Promise<void>;
  remove(id: string): Promise<void>;
  refreshList(): Promise<void>;
  saveSettings(patch: Partial<Settings>): Promise<void>;
}

export interface StoreOptions {
  /** Runs `cb` on the next frame. Tests pass a hand-run scheduler. */
  schedule?: (cb: () => void) => void;
}

/** An event on its way in: `token` names the fresh chat whose send it came from, if any. */
interface Item {
  envelope: UiEnvelope;
  token: number | null;
}

interface Meta {
  loaded: boolean;
  loading: Promise<void> | null;
  /** Live events held while the chat's stored events load. */
  buffer: Item[] | null;
  /** The highest stored seq applied, per session. */
  seen: Map<string, number>;
}

export function createStore(api: Api, options: StoreOptions = {}): Store {
  let state: StoreState = {
    bootstrap: null,
    list: [],
    chats: {},
    open: { kind: 'fresh', token: 0, workspace: '', draft: '', pending: null, error: null },
  };
  const listeners = new Set<() => void>();
  const metas = new Map<string, Meta>();
  const freshStarts = new Map<number, Promise<string>>();
  let nextToken = 1;
  let startPromise: Promise<void> | null = null;
  let latestSettings: Settings | null = null;
  let desiredSettings: Settings | null = null;
  let savingSettings: Promise<void> | null = null;

  const set = (next: StoreState) => {
    state = next;
    listeners.forEach((l) => l());
  };
  const patchChat = (id: string, change: (c: Chat) => Chat) => {
    set({ ...state, chats: { ...state.chats, [id]: change(state.chats[id] ?? emptyChat(id)) } });
  };
  const setFresh = (token: number, change: (f: Extract<OpenChat, { kind: 'fresh' }>) => Extract<OpenChat, { kind: 'fresh' }>) => {
    if (state.open.kind === 'fresh' && state.open.token === token) set({ ...state, open: change(state.open) });
  };
  const metaOf = (id: string): Meta => {
    let m = metas.get(id);
    if (!m) {
      m = { loaded: false, loading: null, buffer: null, seen: new Map() };
      metas.set(id, m);
    }
    return m;
  };

  const onEventsFor =
    (token: number | null): OnEvents =>
    (events) => events.forEach((envelope) => batcher.push({ envelope, token }));

  function applyEvents(id: string, envelopes: UiEnvelope[]) {
    const m = metaOf(id);
    m.loaded = true;
    const events = freshEvents(m.seen, envelopes);
    if (events.length === 0) {
      if (!state.chats[id]) set({ ...state, chats: { ...state.chats, [id]: emptyChat(id) } });
      return;
    }
    let chat = apply(state.chats[id] ?? emptyChat(id), events);
    const close = [...events].reverse().find((e) => e.event.type === 'run_closed');
    let next: string | null = null;
    if (close) {
      const open = state.open.kind === 'chat' && state.open.id === id;
      const turn = chat.turns.find((t) => t.session === close.session && t.turn === close.turn);
      const step = afterRunClosed(chat, turn?.end?.status);
      chat = { ...chat, unread: chat.unread || !open, queue: step.queue, draft: step.draft };
      next = step.send;
      void refreshList();
    }
    set({ ...state, chats: { ...state.chats, [id]: chat } });
    if (next !== null) void sendTo(id, next);
  }

  /** A fresh chat takes the id its send was given, the first time that send names one. */
  function adoptFresh(token: number, id: string) {
    const open = state.open;
    if (open.kind !== 'fresh' || open.token !== token) return;
    metaOf(id).loaded = true;
    const chat = state.chats[id] ?? { ...emptyChat(id), draft: open.draft, pending: open.pending, error: open.error, running: true };
    set({ ...state, open: { kind: 'chat', id }, chats: { ...state.chats, [id]: chat } });
  }

  function deliver(items: Item[]) {
    let i = 0;
    while (i < items.length) {
      const id = items[i].envelope.conversation;
      const run: Item[] = [];
      while (i < items.length && items[i].envelope.conversation === id) run.push(items[i++]);
      const token = run.find((it) => it.token !== null)?.token ?? null;
      if (token !== null) adoptFresh(token, id);
      const m = metaOf(id);
      if (m.buffer) m.buffer.push(...run);
      else applyEvents(id, run.map((it) => it.envelope));
    }
  }

  const batcher = createBatcher<Item>(deliver, options.schedule);

  function ensureLoaded(id: string): Promise<void> {
    const m = metaOf(id);
    if (m.loaded) return Promise.resolve();
    if (m.loading) return m.loading;
    m.buffer = [];
    m.loading = api.openConversation(id).then(
      (view) => {
        const buffered = m.buffer ?? [];
        m.buffer = null;
        applyEvents(id, view.events);
        // The view already holds everything up to the last buffered event it covers. A live event
        // that came before that point was overtaken by the view, so it is dropped.
        const lastCovered = findLast(buffered, (it) => it.envelope.seq !== null && it.envelope.seq <= (m.seen.get(it.envelope.session) ?? 0));
        applyEvents(
          id,
          buffered.filter((it, k) => k >= lastCovered || it.envelope.seq !== null).map((it) => it.envelope),
        );
      },
      (e: unknown) => {
        m.buffer = null;
        m.loading = null;
        throw e;
      },
    );
    return m.loading;
  }

  async function sendTo(id: string, text: string): Promise<void> {
    // A loaded chat sends at once; the load is only waited for when it is still in progress.
    if (!metaOf(id).loaded) await ensureLoaded(id);
    const wasRunning = (state.chats[id] ?? emptyChat(id)).running;
    const workspace = state.list.find((c) => c.id === id)?.workspace ?? '';
    patchChat(id, (c) => ({ ...c, pending: text, draft: '', error: null, running: true }));
    try {
      await api.sendMessage({ conversation: id, workspace, goal: text, ...runDefaults(state.bootstrap) }, onEventsFor(null));
    } catch (e) {
      patchChat(id, (c) => ({ ...c, pending: null, running: wasRunning, draft: restoreDraft(text, c.draft), error: errorText(e) }));
    }
  }

  async function sendFresh(token: number, text: string): Promise<void> {
    const starting = freshStarts.get(token);
    if (starting) {
      // A second send while the chat is starting goes to it, after its id is known.
      const id = await starting.catch(() => null);
      if (id !== null) await sendTo(id, text);
      else setFresh(token, (f) => ({ ...f, draft: restoreDraft(text, f.draft) }));
      return;
    }
    const open = state.open;
    if (open.kind !== 'fresh' || open.token !== token) return;
    setFresh(token, (f) => ({ ...f, pending: text, draft: '', error: null }));
    const start = api
      .sendMessage({ conversation: null, workspace: open.workspace, goal: text, ...runDefaults(state.bootstrap) }, onEventsFor(token))
      .then((started) => {
        adoptFresh(token, started.conversation);
        return started.conversation;
      });
    freshStarts.set(token, start);
    try {
      await start;
    } catch (e) {
      freshStarts.delete(token);
      setFresh(token, (f) => ({ ...f, pending: null, draft: restoreDraft(text, f.draft), error: errorText(e) }));
    }
  }

  async function refreshList(): Promise<void> {
    try {
      // Read the list first: the state may change while it loads, and must not be copied before.
      const list = await api.listConversations();
      set({ ...state, list });
    } catch {
      // The list is only a view of the store; the next run closing or action refreshes it.
    }
  }

  const freshChat = (workspace: string): OpenChat => ({
    kind: 'fresh',
    token: nextToken++,
    workspace,
    draft: '',
    pending: null,
    error: null,
  });

  async function doStart(): Promise<void> {
    const boot = await api.bootstrap();
    set({
      ...state,
      bootstrap: boot,
      list: boot.conversations,
      open: boot.running[0] ? { kind: 'chat', id: boot.running[0] } : freshChat(boot.settings.workspace ?? ''),
    });
    const loads: Promise<void>[] = [];
    for (const id of boot.running) {
      patchChat(id, (c) => ({ ...c, running: true }));
      // The attach starts with the load: its events wait in the chat's buffer until the view is in.
      loads.push(ensureLoaded(id).catch((e: unknown) => patchChat(id, (c) => ({ ...c, error: errorText(e) }))));
      api.attachRun(id, onEventsFor(null)).catch((e: unknown) => patchChat(id, (c) => ({ ...c, error: errorText(e) })));
    }
    await Promise.all(loads);
  }

  return {
    getState: () => state,
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    start() {
      startPromise ??= doStart();
      return startPromise;
    },
    openChat(id) {
      const chats = state.chats[id] ? { ...state.chats, [id]: { ...state.chats[id], unread: false } } : state.chats;
      set({ ...state, open: { kind: 'chat', id }, chats });
      ensureLoaded(id).catch((e: unknown) => patchChat(id, (c) => ({ ...c, error: errorText(e) })));
    },
    newChat(workspace) {
      set({ ...state, open: freshChat(workspace ?? state.bootstrap?.settings.workspace ?? '') });
    },
    async send(text) {
      if (text.trim() === '') return;
      const open = state.open;
      if (open.kind === 'chat') return sendTo(open.id, text);
      return sendFresh(open.token, text);
    },
    async stop() {
      if (state.open.kind === 'chat') await api.stopRun(state.open.id);
    },
    async answer(callId, answer) {
      const open = state.open;
      if (open.kind !== 'chat') return;
      const card = (state.chats[open.id] ?? emptyChat(open.id)).approval;
      if (!card || card.callId !== callId) {
        patchChat(open.id, (c) => ({ ...c, error: 'That question is no longer open.' }));
        return;
      }
      try {
        await api.answerApproval(open.id, callId, card.command, answer);
      } catch (e) {
        patchChat(open.id, (c) => ({ ...c, error: errorText(e) }));
      }
    },
    setDraft(text) {
      if (state.open.kind === 'fresh') set({ ...state, open: { ...state.open, draft: text } });
      else if (state.open.kind === 'chat') patchChat(state.open.id, (c) => ({ ...c, draft: text }));
    },
    queueText(text) {
      if (state.open.kind !== 'chat') return;
      patchChat(state.open.id, (c) => ({ ...c, queue: [...c.queue, text], draft: '' }));
    },
    removeQueued(index) {
      if (state.open.kind !== 'chat') return;
      patchChat(state.open.id, (c) => ({ ...c, queue: c.queue.filter((_, k) => k !== index) }));
    },
    async rename(id, title) {
      await api.renameConversation(id, title);
      await refreshList();
    },
    async remove(id) {
      await api.deleteConversation(id);
      metas.delete(id);
      const chats = { ...state.chats };
      delete chats[id];
      const open = state.open.kind === 'chat' && state.open.id === id ? freshChat(state.bootstrap?.settings.workspace ?? '') : state.open;
      set({ ...state, chats, open });
      await refreshList();
    },
    refreshList,
    saveSettings(patch) {
      const base = latestSettings ?? state.bootstrap?.settings;
      if (!base) return Promise.resolve();
      latestSettings = { ...base, ...patch };
      desiredSettings = latestSettings;
      savingSettings ??= drainSettings();
      return savingSettings;
    },
  };

  // One save at a time. Settings changed while one is in flight go out after it, as one save.
  async function drainSettings(): Promise<void> {
    try {
      while (desiredSettings) {
        const next = desiredSettings;
        desiredSettings = null;
        const boot = await api.saveSettings(next);
        if (!desiredSettings) set({ ...state, bootstrap: boot });
      }
    } finally {
      savingSettings = null;
    }
  }
}
