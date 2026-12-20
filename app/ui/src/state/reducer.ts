// The reducer: one pure function from a chat and a batch of typed events to the chat after them.
// Turn rules are in steps.ts; this file routes each event to its turn or to the chat.
import type { UiEnvelope } from '../bindings/UiEnvelope';
import type { UiEvent } from '../bindings/UiEvent';
import { placeholderTurn, settleTurn, turnStep } from './steps';
import { type Chat, type Turn } from './types';

export function apply(chat: Chat, events: UiEnvelope[]): Chat {
  return events.reduce(applyOne, chat);
}

function applyOne(chat: Chat, envelope: UiEnvelope): Chat {
  const e = envelope.event;
  switch (e.type) {
    case 'turn_started':
      return startTurn(chat, envelope, e);
    case 'approval_asked':
      // The card is for a live run only: a reopened chat with an unanswered question shows none.
      if (!chat.running) return chat;
      return {
        ...chat,
        approval: { callId: e.call_id, tool: e.tool, command: e.command, folder: e.folder, covers: e.covers },
      };
    case 'approval_answered':
      return chat.approval?.callId === e.call_id ? { ...chat, approval: undefined } : chat;
    case 'run_closed':
      return closeRun(chat, envelope, e.saved);
    case 'incomplete':
      return editTurn(chat, envelope, (t) => ({ ...t, incomplete: true }));
    case 'model_call':
    case 'model_reply':
    case 'reasoning_delta':
    case 'text_delta':
    case 'answer_delta':
    case 'call_drafted':
    case 'tool_started':
    case 'tool_done':
    case 'guard':
    case 'compacted':
    case 'budget':
    case 'cancelled':
    case 'restarted':
    case 'ended':
      // Any turn event clears the card: the question it asked is over, or was never going to be answered here.
      return { ...editTurn(chat, envelope, (t) => turnStep(t, e)), approval: undefined };
    default:
      // An event from a newer build: the view draws what it knows and skips the rest.
      return chat;
  }
}

function indexOfTurn(turns: Turn[], envelope: UiEnvelope): number {
  return turns.findIndex((t) => t.session === envelope.session && t.turn === envelope.turn);
}

/** Applies `change` to the envelope's turn, creating the turn if it is not there yet. */
function editTurn(chat: Chat, envelope: UiEnvelope, change: (t: Turn) => Turn): Chat {
  const i = indexOfTurn(chat.turns, envelope);
  if (i < 0) {
    const created = change(placeholderTurn(envelope.session, envelope.turn, envelope.at));
    return { ...chat, turns: [...chat.turns, created] };
  }
  const current = chat.turns[i];
  const next = change(current);
  if (next === current) return chat;
  return { ...chat, turns: chat.turns.map((t, j) => (j === i ? next : t)) };
}

function startTurn(chat: Chat, envelope: UiEnvelope, e: Extract<UiEvent, { type: 'turn_started' }>): Chat {
  const turn: Turn = {
    ...placeholderTurn(envelope.session, envelope.turn, envelope.at),
    goal: e.goal,
    model: e.model,
  };
  // A turn already seen is reset, not added again: an attach replays a turn from its start.
  const i = indexOfTurn(chat.turns, envelope);
  // A new turn means the earlier turns have ended: their open calls are settled.
  const turns = i < 0 ? [...chat.turns.map(settleTurn), turn] : chat.turns.map((t, j) => (j === i ? turn : settleTurn(t)));
  // The message just sent has its turn now, so its pending line goes. A new turn also ends any card
  // an older run left open.
  return { ...chat, turns, pending: null, approval: undefined };
}

/**
 * A close for the latest turn, with no newer send pending, ends the run. A close for an older turn,
 * or while a newer send waits, only records whether that older turn was saved.
 */
function closeRun(chat: Chat, envelope: UiEnvelope, saved: boolean): Chat {
  const i = indexOfTurn(chat.turns, envelope);
  const turns = i < 0 ? chat.turns : chat.turns.map((t, j) => (j === i ? { ...settleTurn(t), saved, unsavedBy: saved ? undefined : ('run' as const) } : t));
  const older = i >= 0 && (i !== chat.turns.length - 1 || chat.pending !== null);
  if (older) return { ...chat, turns };
  return { ...chat, turns, running: false, approval: undefined, pending: null };
}
