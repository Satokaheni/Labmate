// The turn rules: how each event changes one turn's steps, answer and end. Live-only steps are
// marked `live` and are dropped when the stored reply for their call arrives, so a live run and a
// reopened chat end up with the same steps.
import type { UiEvent } from '../bindings/UiEvent';
import type { CallView } from '../bindings/CallView';
import type { Chat, Step, Turn } from './types';
import { findLast } from './helpers';

/** The harness's answer tool. It is shown as the answer, never as a row. */
export const FINISH = 'finish';

type Event = UiEvent;

export function placeholderTurn(session: string, turn: number, at: number): Turn {
  return { session, turn, startedAt: at, goal: '', model: '', steps: [], answer: '', answering: false };
}

/** The steps a call streamed before its reply: the think and text of the current call. */
function dropStreamed(steps: Step[]): Step[] {
  return steps.filter((s) => !(((s.kind === 'think' || s.kind === 'text') && s.live) || (s.kind === 'tool' && s.state === 'drafting')));
}

function appendLive(steps: Step[], kind: 'think' | 'text', text: string): Step[] {
  const last = steps[steps.length - 1];
  if (last && last.kind === kind && last.live) {
    return [...steps.slice(0, -1), { ...last, text: last.text + text }];
  }
  return [...steps, { kind, text, live: true }];
}

function hasTool(steps: Step[], id: string): boolean {
  return toolIndex(steps, id) >= 0;
}

/** The newest row with this id: a server may reuse an id within one turn. */
function toolIndex(steps: Step[], id: string): number {
  return findLast(steps, (s) => s.kind === 'tool' && s.id === id);
}

/** The row a result belongs to: the first one still running with this id, else the newest. */
function resultIndex(steps: Step[], id: string): number {
  const running = steps.findIndex((s) => s.kind === 'tool' && s.id === id && s.state === 'running');
  return running >= 0 ? running : toolIndex(steps, id);
}

function withTool(steps: Step[], id: string, change: (row: Extract<Step, { kind: 'tool' }>) => Step): Step[] {
  const i = resultIndex(steps, id);
  if (i < 0) return steps;
  const row = steps[i] as Extract<Step, { kind: 'tool' }>;
  return steps.map((s, j) => (j === i ? change(row) : s));
}

function draftRow(index: number, name: string): Step {
  const call: CallView = { id: `draft-${index}`, name, label: name, detail: '', added: null, removed: null, arguments: '' };
  return { kind: 'tool', id: call.id, call, state: 'drafting' };
}

function replyTurn(t: Turn, e: Extract<Event, { type: 'model_reply' }>): Turn {
  // A summary call's text is the condensed history, not a reply to the user.
  if (e.summary) return t;
  let steps = dropStreamed(t.steps);
  // The call's time is the reasoning's only when nothing else came with it: an answer is most of the time otherwise.
  const reasoningOnly = !e.text && !e.answer;
  if (e.reasoning) steps = [...steps, { kind: 'think', text: e.reasoning, ms: reasoningOnly ? e.elapsed_ms : undefined, live: false }];
  if (e.text) steps = [...steps, { kind: 'text', text: e.text, live: false }];
  for (const call of e.calls) {
    if (call.name === FINISH) continue;
    steps = [...steps, { kind: 'tool', id: call.id, call, state: 'waiting' }];
  }
  const tokensPerSecond = e.elapsed_ms > 0 ? e.completion_tokens / (e.elapsed_ms / 1000) : 0;
  return {
    ...t,
    steps,
    answer: e.answer ?? '',
    answering: false,
    lastCall: { tokensPerSecond, promptTokens: e.prompt_tokens },
  };
}

function guardStep(t: Turn, e: Extract<Event, { type: 'guard' }>): Turn {
  const row: Step = { kind: 'guard', guard: e.guard, action: e.action, message: e.message };
  // Only a refusal of the finish takes its answer: the answer goes onto the row, not shown as final.
  const refused = e.action === 'refuse' || e.action === 'block';
  if (!refused || t.answer === '') return { ...t, steps: [...t.steps, row] };
  return { ...t, steps: [...t.steps, { ...row, draft: t.answer }], answer: '', answering: false };
}

/**
 * Calls still open when a turn is over: one that never started is `skipped`; one that started and
 * has no result recorded is `unfinished`.
 */
function settleCalls(steps: Step[]): Step[] {
  return steps.map((s) => {
    if (s.kind !== 'tool') return s;
    if (s.state === 'waiting') return { ...s, state: 'skipped' as const };
    if (s.state === 'running') return { ...s, state: 'unfinished' as const };
    return s;
  });
}

/** A turn that is over (its run closed, or the next turn began) settles its open calls. */
export function settleTurn(t: Turn): Turn {
  const steps = settleCalls(t.steps);
  return steps.every((s, i) => s === t.steps[i]) ? t : { ...t, steps };
}

/** A chat that has no run going settles the open calls of every turn in it. */
export function settleChat(chat: Chat): Chat {
  return { ...chat, turns: chat.turns.map(settleTurn) };
}

const COMPACTION_NOTES: Record<string, string> = {
  trim: 'Older tool results trimmed to make room',
  summary: 'Earlier steps summarised to make room',
  overflow: "The request was too long for the model's limit, so earlier steps were condensed",
};

/** The budget's reason in plain words; a reason it does not know is shown as it is. */
export function budgetNote(reason: string): string {
  if (reason === 'deadline') return 'Stopped: the time limit was reached';
  const calls = /iteration budget of (\d+) model calls/.exec(reason);
  if (calls) return `Stopped: the limit of ${calls[1]} model calls was reached`;
  return reason;
}

/** The guard rows that say refused or sent back. */
const isRefusal = (action: string) => action === 'refuse' || action === 'block' || action === 'deny';

function endTurn(t: Turn, e: Extract<Event, { type: 'ended' }>): Turn {
  let steps = settleCalls(dropStreamed(t.steps));
  const last = findLast(steps, (s) => s.kind === 'text');
  if (e.answer && last >= 0) {
    const step = steps[last] as Extract<Step, { kind: 'text' }>;
    if (step.text.trim() === e.answer.trim()) steps = steps.filter((_, i) => i !== last);
  }
  return {
    ...t,
    steps,
    answer: e.answer,
    answering: false,
    end: {
      status: e.status,
      elapsedS: e.elapsed_s,
      // The end line counts what the rows show: the harness's number includes the `finish` call, which
      // is the answer, and counts refusals the guard rows say in words.
      toolCalls: Math.max(0, e.tool_calls - (t.finishCalls ?? 0)),
      guardRefusals: steps.filter((s) => s.kind === 'guard' && isRefusal(s.action)).length,
      tokens: e.tokens,
    },
  };
}

/** One turn-level event applied to its turn. Returns the same object when nothing changes. */
export function turnStep(t: Turn, e: Event): Turn {
  switch (e.type) {
    case 'model_call':
      return { ...t, steps: dropStreamed(t.steps) };
    case 'model_reply':
      return replyTurn(t, e);
    case 'reasoning_delta':
      return { ...t, steps: appendLive(t.steps, 'think', e.text) };
    case 'text_delta':
      return { ...t, steps: appendLive(t.steps, 'text', e.text) };
    case 'answer_delta':
      return { ...t, answer: t.answer + e.text, answering: true };
    case 'call_drafted':
      if (e.name === FINISH) return { ...t, answering: true };
      return { ...t, steps: [...t.steps, draftRow(e.index, e.name)] };
    case 'tool_started': {
      if (e.call.name === FINISH) return { ...t, finishCalls: (t.finishCalls ?? 0) + 1 };
      const row: Step = { kind: 'tool', id: e.id, call: e.call, state: 'running' };
      if (!hasTool(t.steps, e.id)) return { ...t, steps: [...t.steps, row] };
      // The first row still waiting with this id is the one that starts: a repeated id has one row each.
      const waiting = t.steps.findIndex((s) => s.kind === 'tool' && s.id === e.id && s.state === 'waiting');
      const at = waiting >= 0 ? waiting : toolIndex(t.steps, e.id);
      return { ...t, steps: t.steps.map((s, j) => (j === at ? row : s)) };
    }
    case 'tool_done':
      if (!hasTool(t.steps, e.id)) return t;
      return {
        ...t,
        steps: withTool(t.steps, e.id, (row) => ({
          ...row,
          state: e.ok ? 'ok' : 'error',
          ms: e.duration_ms,
          preview: e.preview,
          chars: e.chars,
          cut: e.cut,
          facts: e.facts,
        })),
      };
    case 'guard':
      return guardStep(t, e);
    case 'compacted':
      return { ...t, steps: [...t.steps, { kind: 'note', text: COMPACTION_NOTES[e.stage] ?? `Compacted (${e.stage}).` }] };
    case 'budget':
      // A budget stop has no finish answer: a half-streamed one goes, so live and reopened agree.
      return { ...t, steps: [...dropStreamed(t.steps), { kind: 'note', text: budgetNote(e.reason) }], answer: '', answering: false };
    case 'cancelled':
      return { ...t, steps: dropStreamed(t.steps), answer: '', answering: false };
    case 'restarted':
      return { ...t, steps: dropStreamed(t.steps), answer: '', answering: false };
    case 'ended':
      return endTurn(t, e);
    default:
      return t;
  }
}
