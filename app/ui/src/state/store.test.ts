import { describe, expect, it } from 'vitest';
import type { Api, OnEvents } from '../api/types';
import type { Bootstrap } from '../bindings/Bootstrap';
import type { ConversationView } from '../bindings/ConversationView';
import type { Settings } from '../bindings/Settings';
import type { StartArgs } from '../bindings/StartArgs';
import type { Started } from '../bindings/Started';
import type { UiEnvelope } from '../bindings/UiEnvelope';
import type { UiEvent } from '../bindings/UiEvent';
import { apply } from './reducer';
import { createStore, type Store } from './store';
import { emptyChat, type Chat } from './types';
import { fixture, randomBatches, seeded, storedOnly } from './testing';

// A fake engine: it records what the store asks for and lets a test push events back.

interface SendCall {
  args: StartArgs;
  onEvents: OnEvents;
  resolve: (s: Started) => void;
  reject: (e: unknown) => void;
}

function manualFrames() {
  const frames: Array<() => void> = [];
  return {
    schedule: (cb: () => void) => frames.push(cb),
    run: () => frames.splice(0).forEach((cb) => cb()),
  };
}

const settle = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

function bootstrapWith(running: string[], settings: Partial<Settings> = {}): Bootstrap {
  return {
    settings: { config_dir: null, workspace: null, model: null, turn_budget: null, mode: null, theme: 'system', ...settings },
    config: { state: 'ready', dir: '/cfg', models: [], default_model: 'm1', default_mode: 'workspace-write' },
    conversations: running.map((id) => ({ id, title: id, workspace: '/w', workspace_exists: true, model: 'm1', updated_at: 0, turns: 0 })),
    running,
    mac: false,
    replay: null,
  };
}

interface HarnessOptions {
  running?: string[];
  views?: Record<string, ConversationView>;
  settings?: Partial<Settings>;
  /** Hold every openConversation until the test resolves it. */
  manualOpen?: boolean;
  /** Hold every saveSettings until the test resolves it. */
  slowSave?: boolean;
}

function harness(opts: HarnessOptions = {}) {
  const frames = manualFrames();
  const sends: SendCall[] = [];
  const attaches: Array<{ conversation: string; onEvents: OnEvents }> = [];
  const opens: Array<{ id: string; resolve: (v: ConversationView) => void }> = [];
  const saves: Array<{ settings: Settings; resolve: () => void }> = [];
  const calls = { answers: [] as unknown[][], stops: [] as string[], saved: [] as Settings[], deleted: [] as string[], lists: 0, boots: 0 };
  const views = opts.views ?? {};
  const boot = bootstrapWith(opts.running ?? [], opts.settings);
  const api: Api = {
    bootstrap: async () => {
      calls.boots++;
      return boot;
    },
    saveSettings: (settings) => {
      calls.saved.push(settings);
      const saved = { ...boot, settings };
      if (!opts.slowSave) return Promise.resolve(saved);
      return new Promise<Bootstrap>((resolve) => saves.push({ settings, resolve: () => resolve(saved) }));
    },
    checkModel: async () => ({ answers: true, detail: '' }),
    sendMessage: (args, onEvents) => new Promise<Started>((resolve, reject) => sends.push({ args, onEvents, resolve, reject })),
    attachRun: async (conversation, onEvents) => {
      attaches.push({ conversation, onEvents });
    },
    openConversation: (id) => {
      if (opts.manualOpen) return new Promise<ConversationView>((resolve) => opens.push({ id, resolve }));
      const view = views[id];
      return view ? Promise.resolve(view) : Promise.reject(new Error(`no chat ${id}`));
    },
    stopRun: async (id) => {
      calls.stops.push(id);
      return true;
    },
    answerApproval: async (...args) => {
      calls.answers.push(args);
    },
    listConversations: async () => {
      calls.lists++;
      return boot.conversations;
    },
    renameConversation: async () => {},
    deleteConversation: async (id) => {
      calls.deleted.push(id);
    },
    searchFiles: async () => [],
    openLink: async () => {},
    revealFolder: async () => {},
    chooseFolder: async () => null,
  };
  const store: Store = createStore(api, { schedule: frames.schedule });
  return { store, calls, sends, attaches, opens, saves, frames };
}

function ev(conversation: string, event: UiEvent, extra: Partial<UiEnvelope> = {}): UiEnvelope {
  return { conversation, session: 's1', turn: 1, seq: null, at: 1000, event, ...extra };
}

const turnStarted = (goal = 'Hi'): UiEvent => ({ type: 'turn_started', goal, workspace: '/w', model: 'm1', permission_mode: 'workspace-write' });
const ended = (status: string): UiEvent => ({ type: 'ended', status, answer: '', elapsed_s: 1, tool_calls: 0, guard_refusals: 0, tokens: 0 });

function viewOf(id: string, events: UiEnvelope[] = []): ConversationView {
  return {
    info: { id, title: id, workspace: '/w', workspace_exists: true, model: 'm1', updated_at: 0, turns: 0 },
    events,
    blocked_reason: null,
  };
}

/** The parts of a chat that the stored events and the live run must agree on. */
function shown(chat: Chat) {
  return { turns: chat.turns.map(({ saved: _saved, ...t }) => t), approval: chat.approval };
}

// ---- start

describe('start', () => {
  it('loads the bootstrap and the list of chats once, however often it is called', async () => {
    const h = harness();
    await Promise.all([h.store.start(), h.store.start()]);
    expect(h.calls.boots).toBe(1);
    expect(h.store.getState().list).toEqual(bootstrapWith([]).conversations);
  });

  it('opens the first running chat, and attaches each one from its stored start', async () => {
    const stored = [ev('c1', turnStarted('Stored goal'), { seq: 1 })];
    const h = harness({ running: ['c1'], views: { c1: viewOf('c1', stored) } });
    await h.store.start();
    await settle();
    expect(h.store.getState().open).toEqual({ kind: 'chat', id: 'c1' });
    expect(h.store.getState().chats.c1).toMatchObject({ running: true });
    expect(h.store.getState().chats.c1.turns[0].goal).toBe('Stored goal');
    expect(h.attaches.map((a) => a.conversation)).toEqual(['c1']);
  });

  it('a chat that changes does not change the object of a chat that did not', async () => {
    const h = harness({ views: { c1: viewOf('c1'), c2: viewOf('c2') } });
    h.store.openChat('c1');
    await settle();
    const before = h.store.getState().chats.c1;
    h.store.openChat('c2');
    await settle();
    expect(h.store.getState().chats.c1).toBe(before);
  });
});

// ---- sending

describe('sending in a fresh chat', () => {
  it('has no id until its run starts, and the id is the one the start gives', async () => {
    const h = harness();
    await h.store.start();
    h.store.newChat('/work');
    expect(h.store.getState().open).toMatchObject({ kind: 'fresh', workspace: '/work' });
    expect(h.store.getState().chats).toEqual({});

    const sending = h.store.send('Hello');
    expect(h.sends[0].args).toMatchObject({ conversation: null, workspace: '/work', goal: 'Hello' });
    h.sends[0].resolve({ conversation: 'c9', session: 's9', turn: 1 });
    await sending;
    expect(h.store.getState().open).toEqual({ kind: 'chat', id: 'c9' });
    expect(h.store.getState().chats.c9.pending).toBe('Hello');
  });

  it('an event that names the chat before the start returns opens it', async () => {
    const h = harness();
    await h.store.start();
    h.store.newChat('/work');
    void h.store.send('Hello');
    h.sends[0].onEvents([ev('c9', turnStarted('Hello'), { session: 's9' })]);
    h.frames.run();
    expect(h.store.getState().open).toEqual({ kind: 'chat', id: 'c9' });
    expect(h.store.getState().chats.c9.turns[0].goal).toBe('Hello');
    expect(h.store.getState().chats.c9.pending).toBeNull();
  });

  it('two quick sends start one chat, and the second goes to it', async () => {
    const h = harness();
    await h.store.start();
    h.store.newChat('/work');
    void h.store.send('first');
    void h.store.send('second');
    await settle();
    expect(h.sends).toHaveLength(1);
    h.sends[0].resolve({ conversation: 'c9', session: 's9', turn: 1 });
    await settle();
    expect(h.sends).toHaveLength(2);
    expect(h.sends[1].args).toMatchObject({ conversation: 'c9', goal: 'second' });
  });

  it('a failed start gives the text back to the fresh draft, with the error', async () => {
    const h = harness();
    await h.store.start();
    h.store.newChat('/work');
    const sending = h.store.send('Hello');
    h.sends[0].reject("Labmate couldn't start this chat.");
    await sending;
    expect(h.store.getState().open).toMatchObject({
      kind: 'fresh',
      draft: 'Hello',
      pending: null,
      error: "Labmate couldn't start this chat.",
    });
  });
});

describe('sending in an open chat', () => {
  it('shows the message at once as pending, and turn_started replaces it', async () => {
    const h = harness({ views: { c1: viewOf('c1') } });
    h.store.openChat('c1');
    await settle();
    h.store.setDraft('Next');
    void h.store.send('Next');
    expect(h.store.getState().chats.c1).toMatchObject({ pending: 'Next', draft: '', running: true });
    h.sends[0].onEvents([ev('c1', turnStarted('Next'))]);
    h.frames.run();
    expect(h.store.getState().chats.c1.pending).toBeNull();
  });

  it('a failed send returns the text to the draft, keeps the error and leaves the chat not running', async () => {
    const h = harness({ views: { c1: viewOf('c1') } });
    h.store.openChat('c1');
    await settle();
    const sending = h.store.send('Next');
    // The user types while the send is in flight; the failed text goes back in front of it.
    h.store.setDraft('later');
    h.sends[0].reject('That chat is already running.');
    await sending;
    expect(h.store.getState().chats.c1).toMatchObject({
      pending: null,
      draft: 'Next\n\nlater',
      error: 'That chat is already running.',
      running: false,
    });
  });

  it('sends with the settings model, mode and turn budget', async () => {
    const h = harness({ running: [], views: { c1: viewOf('c1') }, settings: { model: 'big-model', mode: 'read-only', turn_budget: 12 } });
    await h.store.start();
    h.store.openChat('c1');
    await settle();
    void h.store.send('Go');
    expect(h.sends[0].args).toMatchObject({ conversation: 'c1', model: 'big-model', mode: 'read-only', turn_budget: 12 });
  });
});

// ---- events: stored, live, and the seams between them

describe('events for a chat', () => {
  it('a stored event the view already gave is not applied again when an attach replays it', async () => {
    const full = fixture('clean');
    const id = full[0].conversation;
    const h = harness({ running: [id], views: { [id]: viewOf(id, storedOnly(full.slice(0, 4))) } });
    await h.store.start();
    await settle();
    h.attaches[0].onEvents(full);
    h.frames.run();
    expect(shown(h.store.getState().chats[id])).toEqual(shown(apply({ ...emptyChat(id), running: true }, full)));
  });

  it('events that arrive while a chat loads are kept; a delta the view overtook is dropped, and no stored event is doubled', async () => {
    const id = 'c1';
    const h = harness({ running: [id], manualOpen: true });
    const start = h.store.start();
    await settle();
    // The attach runs alongside the load, so its events wait in the buffer.
    const streamed = (text: string) => ev(id, { type: 'text_delta', text });
    const stored1 = ev(id, turnStarted(), { seq: 1 });
    const stored2 = ev(id, { type: 'model_call', summary: false }, { seq: 2 });
    h.attaches[0].onEvents([streamed('stale'), stored2, streamed('fresh')]);
    h.frames.run();
    // The view has stored events 1 and 2, so the stale delta (before event 2) is superseded.
    h.opens[0].resolve(viewOf(id, [stored1, stored2]));
    await start;
    await settle();
    h.frames.run();
    expect(h.store.getState().chats[id].turns[0].steps).toEqual([{ kind: 'text', text: 'fresh', live: true }]);
  });

  it('a turn_started replayed from the store does not wipe what the chat already shows', async () => {
    const reply = ev(
      'c1',
      { type: 'model_reply', summary: false, text: 'Looking.', reasoning: null, calls: [], answer: null, elapsed_ms: 10, prompt_tokens: 0, completion_tokens: 0, reasoning_tokens: 0 },
      { seq: 2 },
    );
    const h = harness({ running: ['c1'], views: { c1: viewOf('c1', [ev('c1', turnStarted(), { seq: 1 }), reply]) } });
    await h.store.start();
    await settle();
    h.attaches[0].onEvents([ev('c1', turnStarted(), { seq: 1 }), reply]);
    h.frames.run();
    expect(h.store.getState().chats.c1.turns[0].steps).toEqual([{ kind: 'text', text: 'Looking.', live: false }]);
  });

  it('a running chat shows its approval card, and an answer sends the command the card showed', async () => {
    const h = harness({ running: ['c1'], views: { c1: viewOf('c1') } });
    await h.store.start();
    await settle();
    h.attaches[0].onEvents([
      ev('c1', { type: 'approval_asked', call_id: 'a1', tool: 'shell', command: 'rm -rf build', folder: '/w', covers: null }, { seq: 1 }),
    ]);
    h.frames.run();
    expect(h.store.getState().chats.c1.approval).toMatchObject({ callId: 'a1', command: 'rm -rf build' });
    await h.store.answer('a1', 'allow_once');
    expect(h.calls.answers).toEqual([['c1', 'a1', 'rm -rf build', 'allow_once']]);
  });

  it('answering a question that is no longer open sends nothing and says so', async () => {
    const h = harness({ running: ['c1'], views: { c1: viewOf('c1') } });
    await h.store.start();
    await settle();
    await h.store.answer('gone', 'reject');
    expect(h.calls.answers).toEqual([]);
    expect(h.store.getState().chats.c1.error).toBe('That question is no longer open.');
  });

  it('the same events in any batches give the chat they give alone', async () => {
    const full = fixture('guard');
    const id = full[0].conversation;
    const expected = shown(apply({ ...emptyChat(id), running: true }, full));
    for (let seed = 1; seed <= 10; seed++) {
      const h = harness({ running: [id], views: { [id]: viewOf(id) } });
      await h.store.start();
      await settle();
      for (const batch of randomBatches(full, seeded(seed))) {
        h.attaches[0].onEvents(batch);
        h.frames.run();
      }
      expect(shown(h.store.getState().chats[id]), `seed ${seed}`).toEqual(expected);
    }
  });

  it('two running chats, fed in turns, each end with the state they get alone', async () => {
    const a = fixture('stream');
    const b = fixture('clean');
    const [idA, idB] = [a[0].conversation, b[0].conversation];
    const h = harness({ running: [idA, idB], views: { [idA]: viewOf(idA), [idB]: viewOf(idB) } });
    await h.store.start();
    await settle();
    const deliverA = h.attaches.find((x) => x.conversation === idA)!.onEvents;
    const deliverB = h.attaches.find((x) => x.conversation === idB)!.onEvents;
    const rng = seeded(7);
    let i = 0;
    let j = 0;
    while (i < a.length || j < b.length) {
      const takeA = j >= b.length || (i < a.length && rng() < 0.5);
      if (takeA) deliverA([a[i++]]);
      else deliverB([b[j++]]);
      if (rng() < 0.3) h.frames.run();
    }
    h.frames.run();
    expect(shown(h.store.getState().chats[idA])).toEqual(shown(apply({ ...emptyChat(idA), running: true }, a)));
    expect(shown(h.store.getState().chats[idB])).toEqual(shown(apply({ ...emptyChat(idB), running: true }, b)));
  });
});

// ---- run_closed: unread, the list, and the queue

describe('when a run closes', () => {
  it('in a chat that is not open, it marks the chat unread and refreshes the list', async () => {
    const h = harness({ running: ['c1'], views: { c1: viewOf('c1'), c2: viewOf('c2') } });
    await h.store.start();
    await settle();
    h.store.openChat('c2');
    await settle();
    h.attaches[0].onEvents([ev('c1', { type: 'run_closed', saved: true })]);
    h.frames.run();
    await settle();
    expect(h.store.getState().chats.c1.unread).toBe(true);
    expect(h.calls.lists).toBeGreaterThan(0);
  });

  it('a done turn with queued messages sends the first one, and the rest stay queued', async () => {
    const h = harness({ running: ['c1'], views: { c1: viewOf('c1') } });
    await h.store.start();
    await settle();
    h.store.openChat('c1');
    h.store.queueText('a');
    h.store.queueText('b');
    h.attaches[0].onEvents([
      ev('c1', turnStarted('Earlier'), { seq: 1 }),
      ev('c1', ended('done'), { seq: 2 }),
      ev('c1', { type: 'run_closed', saved: true }),
    ]);
    h.frames.run();
    await settle();
    expect(h.sends).toHaveLength(1);
    expect(h.sends[0].args).toMatchObject({ conversation: 'c1', goal: 'a' });
    expect(h.store.getState().chats.c1.queue).toEqual(['b']);
  });

  it('a turn that did not end done gathers the queue above the draft and sends nothing', async () => {
    const h = harness({ running: ['c1'], views: { c1: viewOf('c1') } });
    await h.store.start();
    await settle();
    h.store.openChat('c1');
    h.store.queueText('a');
    h.store.queueText('b');
    h.store.setDraft('typing');
    h.attaches[0].onEvents([
      ev('c1', turnStarted('Earlier'), { seq: 1 }),
      ev('c1', ended('cancelled'), { seq: 2 }),
      ev('c1', { type: 'run_closed', saved: true }),
    ]);
    h.frames.run();
    await settle();
    expect(h.sends).toHaveLength(0);
    expect(h.store.getState().chats.c1).toMatchObject({ queue: [], draft: 'a\n\nb\n\ntyping' });
  });
});

// ---- the draft, the queue, settings and the list

describe('the draft, the queue, settings and the list', () => {
  it('removes one queued message by its place', async () => {
    const h = harness({ views: { c1: viewOf('c1') } });
    h.store.openChat('c1');
    await settle();
    h.store.queueText('a');
    h.store.queueText('b');
    h.store.queueText('c');
    h.store.removeQueued(1);
    expect(h.store.getState().chats.c1.queue).toEqual(['a', 'c']);
  });

  it('merges a settings patch into the saved settings', async () => {
    const h = harness({ settings: { model: 'm1' } });
    await h.store.start();
    await h.store.saveSettings({ theme: 'dark' });
    expect(h.calls.saved[0]).toMatchObject({ model: 'm1', theme: 'dark' });
    expect(h.store.getState().bootstrap?.settings.theme).toBe('dark');
  });

  it('settings saves never overlap: a change made meanwhile is saved after the first, as one', async () => {
    const h = harness({ slowSave: true, settings: { model: 'm1' } });
    await h.store.start();
    const first = h.store.saveSettings({ theme: 'dark' });
    const second = h.store.saveSettings({ model: 'm2' });
    const third = h.store.saveSettings({ mode: 'read-only' });
    await settle();
    expect(h.saves).toHaveLength(1);
    expect(h.saves[0].settings).toMatchObject({ theme: 'dark', model: 'm1' });

    h.saves[0].resolve();
    await settle();
    expect(h.saves).toHaveLength(2);
    expect(h.saves[1].settings).toMatchObject({ theme: 'dark', model: 'm2', mode: 'read-only' });

    h.saves[1].resolve();
    await Promise.all([first, second, third]);
    expect(h.calls.saved).toHaveLength(2);
  });

  it('removing the open chat opens a new one', async () => {
    const h = harness({ views: { c1: viewOf('c1') } });
    await h.store.start();
    h.store.openChat('c1');
    await settle();
    await h.store.remove('c1');
    expect(h.calls.deleted).toEqual(['c1']);
    expect(h.store.getState().open).toMatchObject({ kind: 'fresh' });
    expect(h.store.getState().chats.c1).toBeUndefined();
  });

  it('stop asks the engine to stop the open chat', async () => {
    const h = harness({ views: { c1: viewOf('c1') } });
    h.store.openChat('c1');
    await settle();
    await h.store.stop();
    expect(h.calls.stops).toEqual(['c1']);
  });
});
