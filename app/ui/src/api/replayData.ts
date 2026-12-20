// What a replay is made of: the spec from the URL or the environment, the fixtures renumbered to
// sit in a chat, and the chat list that a fixture gives.
import type { ConversationInfo } from '../bindings/ConversationInfo';
import type { UiEnvelope } from '../bindings/UiEnvelope';
import { FIXTURE_NAMES, loadFixture } from './fixtures';

export interface ReplaySpec {
  fixture: string;
  /** Tokens per second for streamed text. */
  rate: number;
  /** Finished turns to put above the live one. */
  history: number;
}

export const DEFAULT_RATE = 60;

/** Reads `stream&rate=100&history=30`, the form the URL and `LABMATE_REPLAY` both use. */
export function parseReplay(spec: string | null): ReplaySpec | null {
  if (!spec) return null;
  const [fixture, ...rest] = spec.split('&');
  const params = new URLSearchParams(rest.join('&'));
  if (!FIXTURE_NAMES.includes(fixture)) {
    throw new Error(`no fixture named ${fixture}; choose one of ${FIXTURE_NAMES.join(', ')}`);
  }
  return {
    fixture,
    rate: Number(params.get('rate') ?? DEFAULT_RATE),
    history: Number(params.get('history') ?? 0),
  };
}

/** Whether a replay spec asks for the speed meter: `meter=1` as one of its parts, as the engine reads it. */
export const meterRequested = (spec: string | null): boolean => spec !== null && spec.split('&').includes('meter=1');

/** The `replay` parameter of a page URL, in the same form as `LABMATE_REPLAY`. */
export function specFromParams(params: URLSearchParams): string | null {
  const fixture = params.get('replay');
  if (fixture === null) return null;
  const rate = params.get('rate') ?? String(DEFAULT_RATE);
  const history = params.get('history') ?? '0';
  return `${fixture}&rate=${rate}&history=${history}`;
}

/** Gives events another conversation, session and turn, and optionally another goal. */
export function remap(
  events: UiEnvelope[],
  where: { conversation: string; session: string; turn: number; goal?: string },
): UiEnvelope[] {
  return events.map((e) => ({
    ...e,
    conversation: where.conversation,
    session: where.session,
    turn: where.turn,
    event:
      where.goal !== undefined && e.event.type === 'turn_started' ? { ...e.event, goal: where.goal } : e.event,
  }));
}

/** `count` finished turns copied from `source`, each with its own goal and answer. */
export function historyTurns(source: UiEnvelope[], count: number): UiEnvelope[] {
  const stored = source.filter((e) => e.seq !== null);
  const out: UiEnvelope[] = [];
  for (let k = 1; k <= count; k++) {
    const tag = `(earlier turn ${k})`;
    for (const e of stored) {
      const event =
        e.event.type === 'turn_started'
          ? { ...e.event, goal: `${e.event.goal} ${tag}` }
          : e.event.type === 'ended'
            ? { ...e.event, answer: `${e.event.answer} ${tag}` }
            : e.event;
      out.push({ ...e, session: `history-${k}`, turn: k, event });
    }
  }
  return out;
}

export function turnCount(events: UiEnvelope[]): number {
  return new Set(events.map((e) => `${e.session}/${e.turn}`)).size;
}

export function infoOf(conversation: string, events: UiEnvelope[], workspaceExists = true): ConversationInfo {
  const started = events.find((e) => e.event.type === 'turn_started');
  const goal = started?.event.type === 'turn_started' ? started.event.goal : '';
  const workspace = started?.event.type === 'turn_started' ? started.event.workspace : '';
  const model = started?.event.type === 'turn_started' ? started.event.model : '';
  return {
    id: conversation,
    title: goal.slice(0, 60),
    workspace,
    workspace_exists: workspaceExists,
    model,
    updated_at: Math.max(0, ...events.map((e) => e.at)),
    turns: turnCount(events),
  };
}

export const isDelta = (e: UiEnvelope) =>
  e.event.type === 'reasoning_delta' || e.event.type === 'text_delta' || e.event.type === 'answer_delta';

export { loadFixture, FIXTURE_NAMES };

/** A streamed text is paced in pieces of about a token: four characters. */
const PIECE_CHARS = 4;

/** Splits each streamed delta into token-sized pieces; other events pass as they are. */
export function splitDeltas(events: UiEnvelope[]): UiEnvelope[] {
  const out: UiEnvelope[] = [];
  for (const e of events) {
    if (!isDelta(e)) {
      out.push(e);
      continue;
    }
    const chars = Array.from((e.event as { text: string }).text);
    for (let i = 0; i < chars.length; i += PIECE_CHARS) {
      const piece = chars.slice(i, i + PIECE_CHARS).join('');
      out.push({ ...e, event: { ...e.event, text: piece } as UiEnvelope['event'] });
    }
  }
  return out;
}

/**
 * When each event is due, in ms from the start. A delta takes `1000 / rate`; any other event takes
 * `gapMs`. Playback waits for these times on the clock, so waits do not add up their own drift.
 */
export function paceOffsets(events: UiEnvelope[], rate: number, gapMs: number): number[] {
  let at = 0;
  return events.map((e) => {
    at += isDelta(e) ? 1000 / rate : gapMs;
    return at;
  });
}
