// The `Api` from recorded runs, for a plain browser and for `LABMATE_REPLAY`. Nothing here calls
// a model or the network: a send plays the stream fixture, and an attach plays the replayed run.
import type { Bootstrap } from '../bindings/Bootstrap';
import type { ConversationInfo } from '../bindings/ConversationInfo';
import type { ModelInfo } from '../bindings/ModelInfo';
import type { Settings } from '../bindings/Settings';
import type { StartArgs } from '../bindings/StartArgs';
import type { UiEnvelope } from '../bindings/UiEnvelope';
import type { Api, OnEvents } from './types';
import { DEFAULT_RATE, FIXTURE_NAMES, historyTurns, infoOf, loadFixture, paceOffsets, parseReplay, remap, specFromParams, splitDeltas } from './replayData';

/** The replay spec of a page's query string, or null when the page is not a replay. */
export function replaySpecFromUrl(search: string): string | null {
  return specFromParams(new URLSearchParams(search));
}


/** The fixture a send plays. */
const SEND_FIXTURE = 'stream';
/** Pause between events that are not streamed text. */
const GAP_MS = 120;

export interface ReplayOptions {
  /** `stream&rate=100&history=30`, or null for the list of fixtures. */
  spec: string | null;
  /** Waits for `ms`. Tests pass a recorder. */
  wait?: (ms: number) => Promise<void>;
  /** The clock, in ms. Tests pass a fake one. */
  now?: () => number;
  mac?: boolean;
}

interface Conv {
  info: ConversationInfo;
  /** Stored events, in order. A live turn joins them when it finishes. */
  stored: UiEnvelope[];
  /** The turn being played, until it is finished or stopped. */
  live: UiEnvelope[] | null;
  playing: boolean;
  stopped: boolean;
  rate: number;
  /** Sessions this chat has had, for numbering the next one. */
  sessions: number;
  /** A playback waiting at a question, until it is answered or stopped. */
  gate: { callId: string; resolve: (answer: string | null) => void } | null;
}

const defaultWait = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, Math.max(0, ms)));

const DEFAULT_SETTINGS: Settings = {
  config_dir: null,
  workspace: null,
  model: null,
  turn_budget: null,
  mode: null,
  theme: 'system',
};

export function createReplayApi(opts: ReplayOptions): Api {
  const wait = opts.wait ?? defaultWait;
  const now = opts.now ?? (() => Date.now());
  // A bad replay name is reported when the view starts, not thrown while the window is made.
  let spec: ReturnType<typeof parseReplay> = null;
  let specError: Error | null = null;
  try {
    spec = parseReplay(opts.spec);
  } catch (e) {
    specError = e instanceof Error ? e : new Error(String(e));
  }
  const convs = new Map<string, Conv>();
  let settings = DEFAULT_SETTINGS;
  let counter = 0;

  // Every fixture is read once the view asks for the replay; the methods wait for that.
  const sources: UiEnvelope[][] = [];
  let sendSource: UiEnvelope[] = [];
  const ready = (async () => {
  const loaded = await Promise.all(FIXTURE_NAMES.map(async (name) => ({ name, events: await loadFixture(name) })));
  for (const { name, events } of loaded) {
    const id = events[0].conversation;
    const picked = spec && spec.fixture === name ? spec : null;
    const replayed = picked !== null;
    const history = picked?.history ?? 0;
    sources.push(events);
    if (name === SEND_FIXTURE) sendSource = events;
    const stored = [
      ...historyTurns(events, history),
      ...(replayed ? [] : events.filter((e) => e.seq !== null)),
    ];
    const live = replayed
      ? remap(events, { conversation: id, session: `${events[0].session}-live`, turn: history + 1 })
      : null;
    const title = infoOf(id, events).title;
    convs.set(id, {
      info: { ...infoOf(id, stored), title },
      stored,
      live,
      playing: false,
      stopped: false,
      rate: picked?.rate ?? DEFAULT_RATE,
      sessions: 0,
      gate: null,
    });
  }
  })();

  const conv = (id: string): Conv => {
    const found = convs.get(id);
    if (!found) throw new Error('That chat no longer exists.');
    return found;
  };

  const refresh = (c: Conv) => {
    c.info = { ...infoOf(c.info.id, c.stored), title: c.info.title };
  };

  /**
   * Plays a live turn to `onEvents` on its schedule. Each event is stamped with the time it plays.
   * A question waits for its answer; a stop ends the turn as cancelled. Whatever plays and is stored
   * is kept with the chat, so reopening it shows the same turn.
   */
  async function play(c: Conv, onEvents: OnEvents): Promise<void> {
    const turn = c.live;
    if (!turn || c.playing) return;
    c.playing = true;
    const pieces = splitDeltas(turn);
    const offsets = paceOffsets(pieces, c.rate, GAP_MS);
    const start = now();
    const head = turn[0];
    const stored: UiEnvelope[] = [];
    let seq = Math.max(0, ...turn.map((e) => e.seq ?? 0));
    let tools = 0;
    let shift = 0;
    const emit = (event: UiEnvelope['event'], recordedSeq: number | null) => {
      const e: UiEnvelope = { ...head, seq: recordedSeq, at: now() / 1000, event };
      if (recordedSeq !== null) stored.push(e);
      onEvents([e]);
    };
    for (let i = 0; i < pieces.length && !c.stopped; i++) {
      const piece = pieces[i];
      await wait(start + shift + offsets[i] - now());
      if (c.stopped) break;
      emit(piece.event, piece.seq);
      if (piece.event.type === 'tool_started') tools++;
      if (piece.event.type === 'approval_asked') {
        const answer = await new Promise<string | null>((resolve) => {
          c.gate = { callId: piece.event.type === 'approval_asked' ? piece.event.call_id : '', resolve };
        });
        c.gate = null;
        if (c.stopped || answer === null) break;
        seq++;
        emit({ type: 'approval_answered', call_id: piece.event.call_id, answer, waited_ms: 0 }, seq);
        // The schedule resumes from the answer, not from the question.
        shift = now() - start - offsets[i];
      }
    }
    if (c.stopped) {
      seq++;
      emit({ type: 'cancelled' }, seq);
      seq++;
      emit({ type: 'ended', status: 'cancelled', answer: '', elapsed_s: (now() - start) / 1000, tool_calls: tools, guard_refusals: 0, tokens: 0 }, seq);
      emit({ type: 'run_closed', saved: false }, null);
    } else if (turn[turn.length - 1].event.type !== 'run_closed') {
      if (!turn.some((e) => e.event.type === 'ended')) {
        // A recording cut short has no end. The replay ends it as cancelled, so the calls still open read as skipped.
        seq++;
        emit({ type: 'ended', status: 'cancelled', answer: '', elapsed_s: (now() - start) / 1000, tool_calls: tools, guard_refusals: 0, tokens: 0 }, seq);
      }
      emit({ type: 'run_closed', saved: true }, null);
    }
    c.stored.push(...stored);
    c.live = null;
    c.playing = false;
    c.stopped = false;
    refresh(c);
  }

  const modelsOf = (): ModelInfo[] => {
    const names = new Set<string>();
    for (const events of sources) for (const e of events) {
      if (e.event.type === 'turn_started') names.add(e.event.model);
    }
    return [...names].map((name) => ({
      name,
      provider: 'openai',
      context_window: 32768,
      turn_budget: 40,
      can_set_budget: true,
    }));
  };

  const bootstrap = async (): Promise<Bootstrap> => {
    if (specError) throw specError;
    await ready;
    const models = modelsOf();
    return {
      settings,
      config: { state: 'ready', dir: 'replay', models, default_model: models[0]?.name ?? '', default_mode: 'workspace-write' },
      conversations: [...convs.values()].map((c) => c.info),
      running: [...convs.values()].filter((c) => c.live !== null).map((c) => c.info.id),
      mac: opts.mac ?? false,
      replay: opts.spec,
    };
  };

  return {
    bootstrap,
    async saveSettings(next: Settings) {
      await ready;
      settings = next;
      return bootstrap();
    },
    async checkModel() {
      await ready;
      return { answers: true, detail: 'Replay: no model is called.' };
    },
    async sendMessage(args: StartArgs, onEvents: OnEvents) {
      await ready;
      let c: Conv;
      if (args.conversation === null) {
        const id = `replay-${++counter}`;
        c = {
          info: { id, title: args.goal.slice(0, 60), workspace: args.workspace, workspace_exists: true, model: args.model, updated_at: Date.now() / 1000, turns: 0 },
          stored: [],
          live: null,
          playing: false,
          stopped: false,
          rate: DEFAULT_RATE,
          sessions: 0,
          gate: null,
        };
        convs.set(id, c);
      } else {
        c = conv(args.conversation);
        if (c.live) throw new Error('That chat is already running.');
      }
      const turn = c.info.turns + 1;
      c.sessions += 1;
      const session = `${c.info.id}-s${c.sessions}`;
      c.live = remap(sendSource, { conversation: c.info.id, session, turn, goal: args.goal });
      void play(c, onEvents);
      return { conversation: c.info.id, session, turn };
    },
    async attachRun(id: string, onEvents: OnEvents) {
      await ready;
      // Returns at once, as the engine's attach does; the events follow on their own.
      void play(conv(id), onEvents);
    },
    async openConversation(id: string) {
      await ready;
      const c = conv(id);
      return { info: c.info, events: c.stored.slice(), blocked_reason: null };
    },
    async stopRun(id: string) {
      await ready;
      const c = convs.get(id);
      if (!c?.playing) return false;
      c.stopped = true;
      c.gate?.resolve(null);
      return true;
    },
    async answerApproval(id: string, callId: string, _command: string, answer: string) {
      await ready;
      const c = conv(id);
      if (c.gate?.callId === callId) c.gate.resolve(answer);
    },
    async listConversations() {
      await ready;
      return [...convs.values()].map((c) => c.info);
    },
    async renameConversation(id: string, title: string) {
      await ready;
      const c = conv(id);
      c.info = { ...c.info, title };
    },
    async deleteConversation(id: string) {
      await ready;
      convs.delete(id);
    },
    async searchFiles() {
      await ready;
      return [];
    },
    async openLink() {},
    async revealFolder() {},
    async chooseFolder() {
      await ready;
      return null;
    },
  };
}
