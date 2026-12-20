// The fake engine and helpers the store tests share: the store is driven by hand, with frames and
// the engine's replies under the test's control.
import type { Api, OnEvents } from '../api/types';
import type { Bootstrap } from '../bindings/Bootstrap';
import type { ModelInfo } from '../bindings/ModelInfo';
import type { ConversationView } from '../bindings/ConversationView';
import type { Settings } from '../bindings/Settings';
import type { StartArgs } from '../bindings/StartArgs';
import type { Started } from '../bindings/Started';
import type { UiEnvelope } from '../bindings/UiEnvelope';
import type { UiEvent } from '../bindings/UiEvent';
import { createStore, type Store } from './store';
import type { Chat } from './types';

export interface SendCall {
  args: StartArgs;
  onEvents: OnEvents;
  resolve: (s: Started) => void;
  reject: (e: unknown) => void;
}

export function manualFrames() {
  const frames: Array<() => void> = [];
  return {
    schedule: (cb: () => void) => frames.push(cb),
    run: () => frames.splice(0).forEach((cb) => cb()),
  };
}

export const settle = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

export function bootstrapWith(running: string[], settings: Partial<Settings> = {}, models: ModelInfo[] = []): Bootstrap {
  return {
    settings: { config_dir: null, workspace: null, model: null, turn_budget: null, mode: null, theme: 'system', ...settings },
    config: { state: 'ready', dir: '/cfg', models, default_model: 'm1', default_mode: 'workspace-write' },
    conversations: running.map((id) => ({ id, title: id, workspace: '/w', workspace_exists: true, model: 'm1', updated_at: 0, turns: 0 })),
    running,
    mac: false,
    replay: null,
  };
}

export interface HarnessOptions {
  running?: string[];
  views?: Record<string, ConversationView>;
  settings?: Partial<Settings>;
  /** Hold every openConversation until the test resolves it. */
  manualOpen?: boolean;
  /** Hold every saveSettings until the test resolves it. */
  slowSave?: boolean;
  /** The engine refuses every attach (the run is not live). */
  refuseAttach?: boolean;
  /** The first this many openConversation calls fail. */
  failOpens?: number;
  /** The first saveSettings fails. */
  failFirstSave?: boolean;
  /** The first bootstrap fails. */
  failFirstBoot?: boolean;
  /** Chats in the list that are not running. */
  listed?: string[];
  /** The attach calls (counted from 1) the engine refuses. */
  refuseAttachCalls?: number[];
  /** Every attach waits until the test lets it through. */
  holdAttach?: boolean;
  /** The first this many deleteConversation calls fail. */
  failDeletes?: number;
  /** The engine fails every stop, and every answer. */
  failStop?: boolean;
  failAnswer?: boolean;
  /** Every deleteConversation waits until the test resolves it. */
  holdDelete?: boolean;
  /** What the folder dialog answers. */
  chooseFolder?: () => Promise<string | null>;
  /** Every listConversations waits until the test resolves it, with the list as it was when asked. */
  holdList?: boolean;
  /** The models the config defines. */
  models?: ModelInfo[];
}

export function harness(opts: HarnessOptions = {}) {
  const frames = manualFrames();
  const sends: SendCall[] = [];
  const attaches: Array<{ conversation: string; onEvents: OnEvents }> = [];
  const opens: Array<{ id: string; resolve: (v: ConversationView) => void }> = [];
  const saves: Array<{ settings: Settings; resolve: () => void }> = [];
  const attachGates: Array<() => void> = [];
  const listReads: Array<{ resolve: () => void }> = [];
  const deletes: Array<{ id: string; resolve: () => void; reject: (e: unknown) => void }> = [];
  const calls = { answers: [] as unknown[][], stops: [] as string[], saved: [] as Settings[], deleted: [] as string[], lists: 0, boots: 0, attachCalls: 0, opened: 0 };
  let deleteFailures = opts.failDeletes ?? 0;
  const views = opts.views ?? {};
  const boot = bootstrapWith(opts.running ?? [], opts.settings, opts.models);
  for (const id of opts.listed ?? []) boot.conversations.push({ id, title: id, workspace: '/w', workspace_exists: true, model: 'm1', updated_at: 0, turns: 0 });
  let openFailures = opts.failOpens ?? 0;
  let saveFailures = opts.failFirstSave ? 1 : 0;
  let bootFailures = opts.failFirstBoot ? 1 : 0;
  const api: Api = {
    bootstrap: async () => {
      calls.boots++;
      if (bootFailures-- > 0) throw new Error('The engine is not answering.');
      return boot;
    },
    saveSettings: (settings) => {
      calls.saved.push(settings);
      if (saveFailures-- > 0) return Promise.reject(new Error('Settings could not be saved.'));
      const saved = { ...boot, settings };
      if (!opts.slowSave) return Promise.resolve(saved);
      return new Promise<Bootstrap>((resolve) => saves.push({ settings, resolve: () => resolve(saved) }));
    },
    checkModel: async () => ({ answers: true, detail: '' }),
    sendMessage: (args, onEvents) => new Promise<Started>((resolve, reject) => sends.push({ args, onEvents, resolve, reject })),
    attachRun: async (conversation, onEvents) => {
      const n = ++calls.attachCalls;
      if (opts.holdAttach) await new Promise<void>((resolve) => attachGates.push(resolve));
      if (opts.refuseAttach || opts.refuseAttachCalls?.includes(n)) throw new Error('NotRunning');
      attaches.push({ conversation, onEvents });
    },
    openConversation: (id) => {
      calls.opened++;
      if (openFailures-- > 0) return Promise.reject(new Error('The chat could not be read.'));
      if (opts.manualOpen) return new Promise<ConversationView>((resolve) => opens.push({ id, resolve }));
      const view = views[id];
      return view ? Promise.resolve(view) : Promise.reject(new Error(`no chat ${id}`));
    },
    stopRun: async (id) => {
      calls.stops.push(id);
      if (opts.failStop) throw new Error('The run could not be stopped.');
      return true;
    },
    answerApproval: async (...args) => {
      if (opts.failAnswer) throw new Error('The question was already over.');
      calls.answers.push(args);
    },
    listConversations: async () => {
      calls.lists++;
      const snapshot = [...boot.conversations];
      if (!opts.holdList) return boot.conversations;
      return new Promise<typeof snapshot>((resolve) => listReads.push({ resolve: () => resolve(snapshot) }));
    },
    renameConversation: async () => {},
    deleteConversation: (id) => {
      calls.deleted.push(id);
      boot.conversations = boot.conversations.filter((c) => c.id !== id);
      if (opts.holdDelete) return new Promise<void>((resolve, reject) => deletes.push({ id, resolve, reject }));
      if (deleteFailures-- > 0) return Promise.reject(new Error('The chat could not be deleted.'));
      return Promise.resolve();
    },
    searchFiles: async () => [],
    openLink: async () => {},
    revealFolder: async () => {},
    chooseFolder: opts.chooseFolder ?? (async () => null),
    recordMeter: async () => {},
  };
  const store: Store = createStore(api, { schedule: frames.schedule });
  return { store, calls, sends, attaches, opens, saves, frames, attachGates, deletes, listReads, boot, opensCount: () => calls.opened };
}

export function ev(conversation: string, event: UiEvent, extra: Partial<UiEnvelope> = {}): UiEnvelope {
  return { conversation, session: 's1', turn: 1, seq: null, at: 1000, event, ...extra };
}

export const turnStarted = (goal = 'Hi'): UiEvent => ({ type: 'turn_started', goal, workspace: '/w', model: 'm1', permission_mode: 'workspace-write' });
export const ended = (status: string): UiEvent => ({ type: 'ended', status, answer: '', elapsed_s: 1, tool_calls: 0, guard_refusals: 0, tokens: 0 });

export function viewOf(id: string, events: UiEnvelope[] = []): ConversationView {
  return {
    info: { id, title: id, workspace: '/w', workspace_exists: true, model: 'm1', updated_at: 0, turns: 0 },
    events,
    blocked_reason: null,
    unsaved: [],
  };
}

/** The parts of a chat that the stored events and the live run must agree on. */
export function shown(chat: Chat) {
  return { turns: chat.turns.map(({ saved: _saved, ...t }) => t), approval: chat.approval };
}
