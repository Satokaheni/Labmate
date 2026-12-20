// The fake engine of the random sessions: its chats, runs and sinks, the api the store talks to, and
// the steps that move a run on and deliver its events. It keeps the pump's rules (see sessions.engine.ts).
import type { Api, OnEvents } from '../api/types';
import type { UiEnvelope } from '../bindings/UiEnvelope';
import type { ConfigState } from '../bindings/ConfigState';
import type { UiEvent } from '../bindings/UiEvent';
import {
  call, ended, modelCall, reply, started,
  type Base, type Conv, type Kind, type Sink, type Step,
} from './sessions.world';
import { seeded } from './testing';

/** The models the fake config defines: `m` takes a thinking budget, `n` does not. `gone` is defined by nothing. */
export const MODELS = [
  { name: 'm', provider: 'openai', context_window: 1000, turn_budget: 10, can_set_budget: true },
  { name: 'n', provider: 'claude_cli', context_window: 1000, turn_budget: 10, can_set_budget: false },
];
const READY: ConfigState = { state: 'ready', dir: '/cfg', models: MODELS, default_model: 'm', default_mode: 'workspace-write' };

/** What a message must run with, for the saved settings at the moment Send was pressed. */
export interface Chosen {
  model: string;
  turn_budget: number | null;
  mode: string;
}

export function createWorld(seed: number, kind: Kind, trace: boolean) {
  const o = { fail: 0, loadFail: 0, incView: 0, incLive: 0, delFail: 0, ...kind };
  const rnd = seeded(seed);
  const pick = (n: number) => Math.floor(rnd() * n);
  const ops: Array<() => void> = [];
  const convs: Record<string, Conv> = {};
  const accepted: string[] = [];
  const bad: string[] = [];
  /** For each text pressed, what the settings said then. A request for that text must match one of them. */
  const chosen = new Map<string, Chosen[]>();
  const log: string[] = [];
  const late: Sink[] = [];
  let ids = 0;
  const L = (x: string) => {
    if (trace) log.push(x);
  };
  for (const id of ['old1', 'old2']) convs[id] = { id, stored: [], run: null, turns: 0 };

  const sinkPush = (k: Sink, e: UiEnvelope) => {
    if (k.owed) {
      if (e.seq) k.missed.push(e);
      return;
    }
    if (e.event.type === 'model_call') k.gap = false;
    if (e.event.type.endsWith('_delta') && k.gap) return;
    k.q.push(e);
  };
  const newSink = (on: OnEvents, gap: boolean): Sink => ({ q: [], on, gap, owed: false, missed: [] });

  /** Starts a turn on `c`: stores its first event and scripts the rest. */
  const begin = (c: Conv, goal: string, sinks: Sink[]) => {
    c.turns++;
    const session = `${c.id}-s${c.turns}`;
    const base: Base = { conversation: c.id, session, turn: c.turns, at: 1 };
    let seq = 1;
    const st = (event: UiEvent): UiEnvelope => ({ ...base, seq: ++seq, event });
    const live = (event: UiEvent): UiEnvelope => ({ ...base, seq: null, event });
    const status = ['done', 'done', 'cancelled', 'blocked'][pick(4)];
    const script: Step[] = [
      st(modelCall),
      live({ type: 'text_delta', text: 'Look' }),
      live({ type: 'text_delta', text: 'ing' }),
      st(reply({ text: 'Looking', calls: [call('a'), call('b')] })),
      st({ type: 'tool_started', id: 'a', call: call('a') }),
    ];
    if (rnd() < 0.4) {
      script.push(
        st({
          type: 'approval_asked', call_id: 'a', tool: 'shell', command: `cmd ${session}`, folder: '/w', covers: null,
        }),
        'gate',
        st({ type: 'approval_answered', call_id: 'a', answer: 'allow_once', waited_ms: 1 }),
      );
    }
    script.push(
      st({ type: 'tool_done', id: 'a', ok: true, duration_ms: 1, preview: '', chars: 0, cut: false, facts: {} as never }),
    );
    if (status === 'done') {
      script.push(
        st(modelCall),
        live({ type: 'answer_delta', text: 'do' }),
        st(reply({ calls: [call('f', 'finish')], answer: 'done' })),
      );
    }
    if (status === 'cancelled') script.push(st({ type: 'cancelled' }));
    script.push(st(ended(status, status === 'done' ? 'done' : 'x')));
    c.run = { script, sinks, gate: false, base };
    const first: UiEnvelope = { ...base, seq: 1, event: started(goal) };
    c.stored.push(first);
    sinks.forEach((k) => sinkPush(k, first));
    return { conversation: c.id, session, turn: c.turns };
  };

  /** What the store reads of a chat: each session, or a marker where the session could not be read. */
  const viewOf = (c: Conv): UiEnvelope[] => {
    const events: UiEnvelope[] = [];
    for (const session of new Set(c.stored.map((e) => e.session))) {
      const mine = c.stored.filter((e) => e.session === session);
      if (rnd() < o.incView) events.push({ ...mine[0], seq: null, event: { type: 'incomplete' } });
      else events.push(...mine);
    }
    return events;
  };

  const running = () => Object.values(convs).filter((c) => c.run);
  const api: Api = {
    bootstrap: async () => ({
      settings: { config_dir: null, workspace: '/w', model: 'm', turn_budget: null, mode: null, theme: 'system' },
      config: READY,
      conversations: [],
      running: running().map((c) => c.id),
      mac: false,
      replay: null,
    }),
    listConversations: async () => [],
    // A save is one of the pending ops: it lands when the random user's turn comes, so a message can be
    // pressed while a choice is still on its way.
    saveSettings: (settings) =>
      new Promise((resolve) => {
        ops.push(() => resolve({ settings, config: READY, conversations: [], running: [], mac: false, replay: null }));
      }),
    checkModel: async () => ({ answers: true, detail: '' }),
    sendMessage: (a, on) =>
      new Promise((res, rej) => {
        let c = a.conversation ? convs[a.conversation] : null;
        L(`  send ${a.conversation ?? 'new'} ${a.goal} ${a.mode} ${a.model} ${a.turn_budget}`);
        const want = chosen.get(a.goal) ?? [];
        if (!want.some((w) => w.model === a.model && w.mode === a.mode && w.turn_budget === a.turn_budget)) {
          bad.push(`SETTINGS ${a.goal} went as ${a.mode}/${a.model}/${a.turn_budget}, pressed as ${JSON.stringify(want)}`);
        }
        if (c?.deleted) {
          ops.push(() => rej('gone'));
          return;
        }
        if (c?.run) {
          ops.push(() => rej('busy'));
          bad.push('sent while running');
          return;
        }
        if (rnd() < o.fail) {
          ops.push(() => rej('setup'));
          return;
        }
        if (!c) {
          const id = `new${++ids}`;
          c = convs[id] = { id, stored: [], run: null, turns: 0 };
        }
        accepted.push(a.goal);
        const started = begin(c, a.goal, [newSink(on, false)]);
        let told = false;
        const tell = () => {
          if (!told) {
            told = true;
            res(started);
          }
        };
        // A late start answers only when the run is over.
        if (!o.lateStart) c.run!.tell = tell;
        ops.push(tell);
      }),
    openConversation: (id) =>
      new Promise((res, rej) => {
        const c = convs[id];
        L(`  load ${id}`);
        const fail = rnd() < o.loadFail;
        ops.push(() => {
          L(`  load ${id} ${fail ? 'fails' : 'ok'}`);
          if (fail || c.deleted) rej('store busy');
          else res({ info: {} as never, events: viewOf(c), blocked_reason: null, unsaved: [] });
        });
      }),
    attachRun: (id, on) =>
      new Promise<void>((res, rej) => {
        const c = convs[id];
        L(`  attach ${id} ${c.run ? 'ok' : 'refused'}`);
        if (!c.run) {
          ops.push(() => {
            L(`  attach ${id} refusal arrives`);
            rej("This chat isn't running.");
          });
          return;
        }
        const k = newSink(on, true);
        c.stored.filter((e) => e.session === c.run!.base.session).forEach((e) => k.q.push(e));
        c.run.sinks.push(k);
        ops.push(() => res());
      }),
    answerApproval: async (id, _callId, command) => {
      const c = convs[id];
      if (!c.run?.gate) throw 'No question';
      if (command !== `cmd ${c.run.base.session}`) bad.push('wrong command answered');
      c.run.gate = false;
    },
    stopRun: async (id) => {
      const c = convs[id];
      if (!c?.run) return false;
      const r = c.run;
      if (r.stopped) return true;
      r.stopped = true;
      r.gate = false;
      const last = c.stored[c.stored.length - 1].seq ?? 0;
      r.script = [
        { ...r.base, seq: last + 1, event: { type: 'cancelled' } },
        { ...r.base, seq: last + 2, event: ended('cancelled', 'x') },
      ];
      return true;
    },
    renameConversation: async () => {},
    deleteConversation: (id) =>
      new Promise<void>((res, rej) => {
        const c = convs[id];
        const refused = !!c.run || rnd() < o.delFail;
        if (!refused) c.deleted = true;
        ops.push(() => (refused ? rej('not deleted') : res()));
      }),
    searchFiles: async () => [],
    openLink: async () => {},
    revealFolder: async () => {},
    chooseFolder: async () => null,
    recordMeter: async () => {},
  };


  const engine = () => {
    const live = running().filter((c) => !c.run!.gate);
    if (!live.length) return;
    const c = live[pick(live.length)];
    const r = c.run!;
    const e = r.script.shift();
    if (e === 'gate') {
      r.gate = true;
      r.sinks.forEach((k) => {
        if (k.owed) {
          k.owed = false;
          k.gap = true;
          k.q.push(...k.missed.splice(0));
        }
      });
      return;
    }
    if (e) {
      if (e.seq) c.stored.push(e);
      r.sinks.forEach((k) => {
        if (rnd() < o.incLive) k.owed = true;
        sinkPush(k, e);
      });
    }
    if (r.script.length) return;
    // The slot is freed before the close is delivered.
    c.run = null;
    r.tell?.();
    r.sinks.forEach((k) => {
      if (k.owed && k.missed.length) k.q.push({ ...r.base, seq: null, event: { type: 'incomplete' } });
      k.q.push({ ...r.base, seq: null, event: { type: 'run_closed', saved: true } });
      late.push(k);
    });
  };
  const sinks = () => [...late, ...running().flatMap((c) => c.run!.sinks)].filter((k) => k.q.length);
  const deliver = () => {
    const ready = sinks();
    if (!ready.length) return;
    const k = ready[pick(ready.length)];
    const batch = k.q.splice(0, 1 + pick(5));
    L(`  deliver ${batch[0].session}: ${batch.map((e) => `${e.event.type}${e.seq ?? ''}`).join(',')}`);
    k.on(batch);
  };

  return { o, rnd, pick, ops, convs, accepted, bad, log, L, begin, api, running, engine, sinks, deliver, chosen };
}
