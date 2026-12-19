// The `Api` from recorded runs, for a plain browser and for `LABMATE_REPLAY`. Nothing here calls
// a model or the network: a send plays the stream fixture, and an attach plays the replayed run.
import type { Bootstrap } from '../bindings/Bootstrap';
import type { ConversationInfo } from '../bindings/ConversationInfo';
import type { ModelInfo } from '../bindings/ModelInfo';
import type { Settings } from '../bindings/Settings';
import type { StartArgs } from '../bindings/StartArgs';
import type { UiEnvelope } from '../bindings/UiEnvelope';
import type { UiEvent } from '../bindings/UiEvent';
import { type Api, type OnEvents } from './types';
import { DEFAULT_RATE, FIXTURE_NAMES, historyTurns, infoOf, isDelta, loadFixture, parseReplay, remap, specFromParams } from './replayData';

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
}

const defaultWait = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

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
  const spec = parseReplay(opts.spec);
  const convs = new Map<string, Conv>();
  let settings = DEFAULT_SETTINGS;
  let counter = 0;

  for (const name of FIXTURE_NAMES) {
    const events = loadFixture(name);
    const id = events[0].conversation;
    const replayed = spec?.fixture === name;
    const history = replayed ? spec.history : 0;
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
      rate: replayed ? spec.rate : DEFAULT_RATE,
    });
  }

  const conv = (id: string): Conv => {
    const found = convs.get(id);
    if (!found) throw new Error('That chat no longer exists.');
    return found;
  };

  const refresh = (c: Conv) => {
    c.info = { ...infoOf(c.info.id, c.stored), title: c.info.title };
  };

  /** Plays a live turn to `onEvents`: deltas at the chat's rate, other events after a short gap. */
  async function play(c: Conv, onEvents: OnEvents): Promise<void> {
    const live = c.live;
    if (!live || c.playing) return;
    c.playing = true;
    for (const e of live) {
      if (c.stopped) break;
      await wait(isDelta(e) ? 1000 / c.rate : GAP_MS);
      if (c.stopped) break;
      onEvents([e]);
    }
    if (c.stopped) {
      const head = live[0];
      const close = (event: UiEvent): UiEnvelope => ({ ...head, seq: null, event });
      onEvents([close({ type: 'cancelled' }), close({ type: 'run_closed', saved: false })]);
    } else {
      c.stored.push(...live.filter((e) => e.seq !== null));
      refresh(c);
    }
    c.live = null;
    c.playing = false;
    c.stopped = false;
  }

  const modelsOf = (): ModelInfo[] => {
    const names = new Set<string>();
    for (const name of FIXTURE_NAMES) for (const e of loadFixture(name)) {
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
      settings = next;
      return bootstrap();
    },
    async checkModel() {
      return { answers: true, detail: 'Replay: no model is called.' };
    },
    async sendMessage(args: StartArgs, onEvents: OnEvents) {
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
        };
        convs.set(id, c);
      } else {
        c = conv(args.conversation);
        if (c.live) throw new Error('That chat is already running.');
      }
      const turn = c.info.turns + 1;
      const session = `${c.info.id}-turn-${turn}`;
      c.live = remap(loadFixture(SEND_FIXTURE), { conversation: c.info.id, session, turn, goal: args.goal });
      void play(c, onEvents);
      return { conversation: c.info.id, session, turn };
    },
    async attachRun(id: string, onEvents: OnEvents) {
      // Returns at once, as the engine's attach does; the events follow on their own.
      void play(conv(id), onEvents);
    },
    async openConversation(id: string) {
      const c = conv(id);
      return { info: c.info, events: c.stored.slice(), blocked_reason: null };
    },
    async stopRun(id: string) {
      const c = convs.get(id);
      if (!c?.playing) return false;
      c.stopped = true;
      return true;
    },
    async answerApproval() {},
    async listConversations() {
      return [...convs.values()].map((c) => c.info);
    },
    async renameConversation(id: string, title: string) {
      const c = conv(id);
      c.info = { ...c.info, title };
    },
    async deleteConversation(id: string) {
      convs.delete(id);
    },
    async searchFiles() {
      return [];
    },
    async openLink() {},
    async revealFolder() {},
    async chooseFolder() {
      return null;
    },
  };
}
