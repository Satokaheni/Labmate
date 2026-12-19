// The one store: every chat, the open chat, the list, and the settings. The engine's events come
// in through `createBatcher` and land in the chat they name. Loading lives in `loading.ts`, sends
// in `sending.ts`; this file is the state and the actions the view calls.
import type { Api } from '../api/types';
import type { Settings } from '../bindings/Settings';
import { createBatcher } from './batcher';
import { type Core, type Item, type Meta, newMeta } from './core';
import { errorText } from './helpers';
import { createLoading } from './loading';
import type { FreshOpen, Store, StoreOptions, StoreState } from './model';
import { createSending } from './sending';
import { emptyChat, type Chat } from './types';

export type { FreshOpen, OpenChat, Store, StoreOptions, StoreState } from './model';

export function createStore(api: Api, options: StoreOptions = {}): Store {
  const freshOpen = (workspace: string, token: number): FreshOpen => ({ kind: 'fresh', token, workspace, draft: '', pending: null, error: null });
  let state: StoreState = {
    bootstrap: null,
    list: [],
    chats: {},
    open: freshOpen('', 0),
    startError: null,
    settingsError: null,
  };
  const listeners = new Set<() => void>();
  const metas = new Map<string, Meta>();
  const gone = new Set<string>();
  const fresh = new Map<number, { workspace: string; text: string }>();
  let nextToken = 1;
  let startPromise: Promise<void> | null = null;
  let latestSettings: Settings | null = null;
  let desiredSettings: Settings | null = null;
  let savingSettings: Promise<void> | null = null;

  const setState = (next: StoreState) => {
    state = next;
    listeners.forEach((l) => l());
  };

  const core: Core = {
    api,
    fresh,
    state: () => state,
    set: setState,
    patchChat(id, change) {
      if (gone.has(id)) return;
      setState({ ...state, chats: { ...state.chats, [id]: change(state.chats[id] ?? emptyChat(id)) } });
    },
    setFresh(token, change) {
      if (state.open.kind === 'fresh' && state.open.token === token) setState({ ...state, open: change(state.open) });
    },
    metaOf(id) {
      let m = metas.get(id);
      if (!m) {
        m = newMeta();
        metas.set(id, m);
      }
      return m;
    },
    isGone: (id) => gone.has(id),
    forget(id) {
      gone.add(id);
      metas.delete(id);
    },
    push: (item: Item) => batcher.push(item),
    onEvents: (token) => (events) => events.forEach((envelope) => batcher.push({ envelope, token })),
    newToken: () => nextToken++,
    refreshList,
  };

  const loading = createLoading(core, (id, text) => void sending.sendTo(id, text, false));
  const sending = createSending(core, loading);
  const batcher = createBatcher<Item>(loading.deliver, options.schedule);

  async function refreshList(): Promise<void> {
    try {
      // Read the list first: the state may change while it loads, and must not be copied before.
      const list = await api.listConversations();
      setState({ ...state, list });
    } catch {
      // The list is only a view of the store; the next run closing or action refreshes it.
    }
  }

  async function doStart(): Promise<void> {
    try {
      const boot = await api.bootstrap();
      setState({
        ...state,
        startError: null,
        bootstrap: boot,
        list: boot.conversations,
        open: boot.running[0] ? { kind: 'chat', id: boot.running[0] } : freshOpen(boot.settings.workspace ?? '', nextToken++),
      });
      await Promise.all(
        boot.running.map(async (id) => {
          loading.wantAttach(id);
          core.patchChat(id, (c) => ({ ...c, running: true }));
          try {
            await loading.ensureLive(id);
          } catch (e) {
            core.patchChat(id, (c) => ({ ...c, error: errorText(e) }));
          }
        }),
      );
    } catch (e) {
      setState({ ...state, startError: errorText(e) });
      startPromise = null;
    }
  }

  // One save at a time. Settings changed while one is in flight go out after it, as one save.
  // A save that fails is reported, and a newer change still goes out.
  async function drainSettings(): Promise<void> {
    try {
      while (desiredSettings) {
        const next = desiredSettings;
        desiredSettings = null;
        try {
          const boot = await api.saveSettings(next);
          if (!desiredSettings) setState({ ...state, bootstrap: boot, settingsError: null });
        } catch (e) {
          setState({ ...state, settingsError: errorText(e) });
        }
      }
    } finally {
      savingSettings = null;
    }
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
      const chat: Chat | undefined = state.chats[id];
      const unread = chat ? { ...chat, unread: false } : undefined;
      if (chat?.turns.some((t) => t.incomplete)) {
        // A chat that could not be read is read again from scratch, not patched over.
        setState({ ...state, open: { kind: 'chat', id }, chats: { ...state.chats, [id]: { ...emptyChat(id), running: chat.running } } });
        loading.reload(id);
      } else {
        setState({ ...state, open: { kind: 'chat', id }, chats: unread ? { ...state.chats, [id]: unread } : state.chats });
      }
      loading.ensureLive(id).catch((e: unknown) => core.patchChat(id, (c) => ({ ...c, error: errorText(e) })));
    },
    newChat(workspace) {
      setState({ ...state, open: freshOpen(workspace ?? state.bootstrap?.settings.workspace ?? '', nextToken++) });
    },
    async send(text) {
      if (text.trim() === '') return;
      await sending.send(state.open, text);
    },
    async stop() {
      if (state.open.kind === 'chat') await api.stopRun(state.open.id);
    },
    answer: (callId, answer) => sending.answer(callId, answer),
    setDraft(text) {
      if (state.open.kind === 'fresh') setState({ ...state, open: { ...state.open, draft: text } });
      else if (state.open.kind === 'chat') core.patchChat(state.open.id, (c) => ({ ...c, draft: text }));
    },
    queueText(text) {
      if (state.open.kind !== 'chat') return;
      core.patchChat(state.open.id, (c) => ({ ...c, queue: [...c.queue, text], draft: '' }));
    },
    removeQueued(index) {
      if (state.open.kind !== 'chat') return;
      core.patchChat(state.open.id, (c) => ({ ...c, queue: c.queue.filter((_, k) => k !== index) }));
    },
    async rename(id, title) {
      await api.renameConversation(id, title);
      await refreshList();
    },
    async remove(id) {
      await api.deleteConversation(id);
      core.forget(id);
      loading.forget(id);
      const chats = { ...state.chats };
      delete chats[id];
      const open = state.open.kind === 'chat' && state.open.id === id ? freshOpen(state.bootstrap?.settings.workspace ?? '', nextToken++) : state.open;
      setState({ ...state, chats, open });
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
}
