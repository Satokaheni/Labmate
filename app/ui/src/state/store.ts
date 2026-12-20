// The one store: every chat, the fresh chats kept by the user, the open one, the list, and the
// settings. The engine's events come in through `createBatcher` and land in the chat they name.
// Loading lives in `loading.ts`, sends in `sending.ts`; this file is the state and the actions the
// view calls.
import type { Api } from '../api/types';
import { createBatcher } from './batcher';
import { type Core, type Item, type Meta, newMeta } from './core';
import { errorText, runDefaults } from './helpers';
import { createLoading } from './loading';
import type { FreshChat, OpenChat, Store, StoreOptions, StoreState } from './model';
import { createSending } from './sending';
import { createSettingsSaver } from './settingsSaver';
import { emptyChat, type Chat, type RunSettings } from './types';

export type { FreshChat, OpenChat, Store, StoreOptions, StoreState } from './model';

export function createStore(api: Api, options: StoreOptions = {}): Store {
  const isEmpty = (f: FreshChat | undefined) => !f || (f.draft.trim() === '' && f.pending === null && f.error === null);
  const freshChat = (token: number, workspace: string, draft = ''): FreshChat => ({ token, workspace, draft, pending: null, error: null, retry: false, queue: [] });
  let nextToken = 1;
  let state: StoreState = {
    bootstrap: null,
    list: [],
    chats: {},
    open: { kind: 'fresh', token: 0 },
    fresh: { 0: freshChat(0, '') },
    startError: null,
    settingsError: null,
    folderError: null,
  };
  const listeners = new Set<() => void>();
  const metas = new Map<string, Meta>();
  const gone = new Set<string>();
  // Chats whose delete the engine has not answered yet: they cannot be opened, and nothing is typed into them.
  const deleting = new Set<string>();
  let startPromise: Promise<void> | null = null;

  const openNow = (): OpenChat => state.open;
  const setState = (next: StoreState) => {
    state = next;
    listeners.forEach((l) => l());
  };
  const settings = createSettingsSaver(api, () => state, setState);
  const saveSettings = settings.save;

  /**
   * Moves to `next`. The fresh chat being left goes if it is empty; one with a draft, a send in
   * flight or an error is kept, so leaving never loses what the user typed.
   */
  function navigate(next: OpenChat, patch: Partial<StoreState> = {}) {
    const base = { ...state, ...patch };
    const fresh = { ...base.fresh };
    const from = state.open;
    const staysOn = next.kind === 'fresh' && from.kind === 'fresh' && next.token === from.token;
    if (from.kind === 'fresh' && !staysOn && isEmpty(fresh[from.token])) delete fresh[from.token];
    setState({ ...base, fresh, open: next });
  }

  /** Makes a new empty fresh chat for a folder, and opens it. */
  function openNewFresh(workspace: string, patch: Partial<StoreState> = {}) {
    const token = nextToken++;
    navigate({ kind: 'fresh', token }, { ...patch, fresh: { ...(patch.fresh ?? state.fresh), [token]: freshChat(token, workspace) } });
  }

  const adopted = new Map<number, string>();
  const core: Core = {
    api,
    state: () => state,
    set: setState,
    patchChat(id, change) {
      if (gone.has(id)) return;
      const before = state.chats[id] ?? emptyChat(id);
      let next = change(before);
      // An error that comes while the user is elsewhere is marked, so the sidebar can say so.
      const here = state.open.kind === 'chat' && state.open.id === id;
      if (next.error !== null && next.error !== before.error && !here) next = { ...next, errorUnseen: true };
      if (next.error === null && next.errorUnseen) next = { ...next, errorUnseen: false };
      setState({ ...state, chats: { ...state.chats, [id]: next } });
    },
    patchFresh(token, change) {
      const f = state.fresh[token];
      if (f) setState({ ...state, fresh: { ...state.fresh, [token]: change(f) } });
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
    adopted,
    onEvents: (token) => (events) => events.forEach((envelope) => batcher.push({ envelope, token })),
    refreshList,
  };

  const loading = createLoading(core, (id, item) => void sending.sendTo(id, item.text, false, item.run));
  const sending = createSending(core, loading);
  const batcher = createBatcher<Item>(loading.deliver, options.schedule);

  let listAsked = 0;
  let listShown = 0;
  async function refreshList(): Promise<void> {
    const mine = ++listAsked;
    try {
      // Read the list first: the state may change while it loads, and must not be copied before.
      const list = await api.listConversations();
      // An older read that comes back late does not undo a newer one (a delete, a rename).
      if (mine < listShown) return;
      listShown = mine;
      setState({ ...state, list });
      // The list may know turns a chat does not show (continued in the command line).
      for (const id of Object.keys(state.chats)) void loading.refreshIfStale(id);
    } catch {
      // The list is only a view of the store; the next run closing or action refreshes it.
    }
  }

  async function doStart(): Promise<void> {
    try {
      const boot = await api.bootstrap();
      // Text typed before the start (in the placeholder fresh chat) is kept, in a fresh chat.
      const placeholder = state.open.kind === 'fresh' ? state.fresh[state.open.token] : undefined;
      const typed = isEmpty(placeholder) ? null : placeholder!;
      if (boot.running[0]) {
        setState({
          ...state,
          startError: null,
          bootstrap: boot,
          list: boot.conversations,
          open: { kind: 'chat', id: boot.running[0] },
          fresh: typed ? { [typed.token]: { ...typed, workspace: typed.workspace || (boot.settings.workspace ?? '') } } : {},
        });
      } else {
        // Nothing is running: the first fresh chat is in the default folder, and keeps what was typed.
        const token = placeholder?.token ?? nextToken++;
        setState({
          ...state,
          startError: null,
          bootstrap: boot,
          list: boot.conversations,
          open: { kind: 'fresh', token },
          fresh: { [token]: freshChat(token, boot.settings.workspace ?? '', placeholder?.draft ?? '') },
        });
      }
      await Promise.all(
        boot.running.map(async (id) => {
          loading.wantAttach(id);
          core.patchChat(id, (c) => ({ ...c, running: true }));
          try {
            await loading.ensureLive(id);
          } catch (e) {
            core.patchChat(id, (c) => ({ ...c, error: errorText(e), retry: false }));
          }
        }),
      );
    } catch (e) {
      setState({ ...state, startError: errorText(e) });
      startPromise = null;
    }
  }

  /** The chat a send is meant for: a fresh chat that has become a chat is followed to it, and one that is gone keeps the text in a new one. */
  function target(to: OpenChat): OpenChat | null {
    if (to.kind === 'fresh' && state.fresh[to.token]) return to;
    const id = to.kind === 'chat' ? to.id : adopted.get(to.token);
    // A chat deleted meanwhile is treated like a fresh chat that is gone. One whose delete is still in flight is not: a refused delete would leave the text in two places.
    return id !== undefined && !gone.has(id) ? { kind: 'chat', id } : null;
  }

  function setWorkspace(folder: string) {
    const open = state.open;
    const f = open.kind === 'fresh' ? state.fresh[open.token] : undefined;
    // A chat that has sent its first message keeps its folder.
    if (!f || f.pending !== null) return;
    core.patchFresh(f.token, (c) => ({ ...c, workspace: folder }));
    void saveSettings({ workspace: folder });
  }

  async function sendText(text: string, to: OpenChat = state.open, run: RunSettings = runDefaults(state.bootstrap)): Promise<void> {
    if (text.trim() === '') return;
    const at = target(to);
    if (at) return sending.send(at, text, run);
    // Its chat is gone: the text is not sent anywhere unasked, and is not dropped either.
    const token = nextToken++;
    setState({ ...state, fresh: { ...state.fresh, [token]: freshChat(token, state.bootstrap?.settings.workspace ?? '', text) } });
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
      // A chat that was deleted is not opened: there is nothing to open, and typing into it would be lost.
      if (gone.has(id) || deleting.has(id)) return;
      const chat: Chat | undefined = state.chats[id];
      const unread = chat ? { ...chat, unread: false, errorUnseen: false } : undefined;
      if (chat?.turns.some((t) => t.incomplete)) {
        // A chat that could not be read is read again from scratch, not patched over.
        // Only the turns and the card are read again: the draft and the queue are the user's, and stay.
        navigate({ kind: 'chat', id }, { chats: { ...state.chats, [id]: { ...unread!, turns: [], approval: undefined } } });
        loading.reload(id);
      } else {
        navigate({ kind: 'chat', id }, { chats: unread ? { ...state.chats, [id]: unread } : state.chats });
      }
      loading
        .ensureLive(id)
        .then(() => refreshList())
        .catch((e: unknown) => core.patchChat(id, (c) => ({ ...c, error: errorText(e), retry: false })));
    },
    newChat(workspace) {
      // The folder chosen last counts even while its save is still going.
      const ws = workspace ?? settings.latest()?.workspace ?? state.bootstrap?.settings.workspace ?? '';
      // An empty fresh chat for this folder is that chat: a second one is not added.
      const existing = Object.values(state.fresh).find((f) => f.workspace === ws && isEmpty(f));
      if (existing) navigate({ kind: 'fresh', token: existing.token });
      else openNewFresh(ws);
    },
    openFresh(token) {
      if (state.fresh[token]) navigate({ kind: 'fresh', token });
    },
    discardFresh(token) {
      const f = state.fresh[token];
      if (!f || f.pending !== null) return;
      const fresh = { ...state.fresh };
      delete fresh[token];
      if (state.open.kind === 'fresh' && state.open.token === token) openNewFresh(f.workspace, { fresh });
      else setState({ ...state, fresh });
    },
    send: (text, to, run) => sendText(text, to, run),
    async stop() {
      if (state.open.kind !== 'chat') return;
      const id = state.open.id;
      try {
        await api.stopRun(id);
      } catch (e) {
        core.patchChat(id, (c) => ({ ...c, error: errorText(e), retry: false }));
      }
    },
    answer: (question, choice) => sending.answer(question, choice),
    setWorkspace,
    async chooseFolder() {
      // An old failure goes as soon as a folder is asked for again.
      setState({ ...state, folderError: null });
      try {
        const path = await api.chooseFolder();
        if (path) setWorkspace(path);
      } catch (e) {
        setState({ ...state, folderError: errorText(e) });
      }
    },
    dismissFolderError() {
      setState({ ...state, folderError: null });
    },
    failSend(to, message) {
      // A fresh chat that became a chat meanwhile gets the error there. The old error goes first, so the same words again count as news.
      const at = target(to);
      if (at?.kind === 'fresh') core.patchFresh(at.token, (f) => ({ ...f, error: message, retry: true }));
      else if (at) {
        core.patchChat(at.id, (c) => ({ ...c, error: null }));
        core.patchChat(at.id, (c) => ({ ...c, error: message, retry: true }));
      }
    },
    dismissError() {
      if (state.open.kind === 'fresh') core.patchFresh(state.open.token, (f) => ({ ...f, error: null, retry: false }));
      else core.patchChat(state.open.id, (c) => ({ ...c, error: null, retry: false }));
    },
    setDraft(text) {
      if (state.open.kind === 'fresh') core.patchFresh(state.open.token, (f) => ({ ...f, draft: text }));
      else core.patchChat(state.open.id, (c) => ({ ...c, draft: text }));
    },
    queueText(text, run = runDefaults(state.bootstrap)) {
      // A fresh chat has no run to queue behind yet: the text goes as a send does.
      if (state.open.kind === 'fresh') {
        void sendText(text, state.open, run);
        return;
      }
      core.patchChat(state.open.id, (c) => ({ ...c, queue: [...c.queue, { text, run }], draft: '' }));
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
      if (gone.has(id) || deleting.has(id)) return;
      const doomed = state.chats[id];
      // A run or a send in flight would lose its text with the chat: the delete waits until it is over.
      if (doomed && (doomed.running || doomed.pending !== null)) throw new Error("This chat has a run or a send in flight, so it can't be deleted yet.");
      deleting.add(id);
      // The user leaves the chat at once: what they type while the delete runs goes to a new fresh chat.
      let leftTo: number | null = null;
      if (state.open.kind === 'chat' && state.open.id === id) {
        openNewFresh(state.bootstrap?.settings.workspace ?? '');
        const now = openNow();
        leftTo = now.kind === 'fresh' ? now.token : null;
      }
      try {
        await api.deleteConversation(id);
      } catch (e) {
        deleting.delete(id);
        // The delete's own menu left with the chat, so the error goes on the chat. The user returns to it
        // unless they have started typing somewhere else meanwhile.
        core.patchChat(id, (c) => ({ ...c, error: errorText(e), retry: false }));
        const here = openNow();
        if (leftTo !== null && here.kind === 'fresh' && here.token === leftTo && isEmpty(state.fresh[leftTo])) navigate({ kind: 'chat', id });
        throw e;
      }
      deleting.delete(id);
      core.forget(id);
      loading.forget(id);
      const chats = { ...state.chats };
      delete chats[id];
      setState({ ...state, chats });
      await refreshList();
    },
    refreshList,
    saveSettings,
    async reloadConfig() {
      const boot = await api.bootstrap();
      // Once the config is usable, the window needs the chats the engine lists with it, as start() sets them.
      setState({ ...state, bootstrap: boot, list: boot.config.state === 'ready' ? boot.conversations : state.list });
    },
  };
}
