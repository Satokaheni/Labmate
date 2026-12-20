// What a chat looks like to the view. The reducer builds it from typed events; nothing here is
// stored by the app.
import type { CallView } from '../bindings/CallView';
import type { Facts } from '../bindings/Facts';
import type { StartArgs } from '../bindings/StartArgs';

/**
 * drafting: the model is writing the call. waiting: the reply lists it, it has not started.
 * skipped: the turn ended before it started it. unfinished: it started and the turn ended with no
 * result recorded for it.
 */
export type ToolState = 'drafting' | 'waiting' | 'running' | 'ok' | 'error' | 'skipped' | 'unfinished';

export type Step =
  | { kind: 'think'; text: string; ms?: number; live: boolean }
  | { kind: 'text'; text: string; live: boolean }
  | {
      kind: 'tool';
      id: string;
      call: CallView;
      state: ToolState;
      ms?: number;
      preview?: string;
      chars?: number;
      cut?: boolean;
      facts?: Facts | null;
    }
  | { kind: 'guard'; guard: string; action: string; message: string; draft?: string }
  | { kind: 'note'; text: string };

/** How a turn ended, from its `ended` event. A turn without one has no `end`. */
export interface End {
  status: string;
  elapsedS: number;
  toolCalls: number;
  guardRefusals: number;
  tokens: number;
}

export interface Turn {
  session: string;
  turn: number;
  startedAt: number;
  goal: string;
  model: string;
  steps: Step[];
  answer: string;
  /** `finish` calls the turn started. They are the answer, never a row, but the harness counts them as tool calls. */
  finishCalls?: number;
  /** A `finish` call is streaming its answer. */
  answering: boolean;
  end?: End;
  /** Whether the turn's history was saved. Only a live run knows this. */
  saved?: boolean;
  /** Who said so: the live run's close, or the engine's list when the chat was read. */
  unsavedBy?: 'run' | 'list';
  lastCall?: { tokensPerSecond: number; promptTokens: number };
  /** Part of this turn could not be read from the store. */
  incomplete?: boolean;
}

export interface Approval {
  callId: string;
  tool: string;
  command: string;
  folder: string;
  covers: string | null;
}

/** What a message runs with. Fixed when Send is pressed, and kept with the text from then on. */
export type RunSettings = Pick<StartArgs, 'model' | 'turn_budget' | 'mode'>;

/** A message waiting behind a run, with what it was sent with. */
export interface Queued {
  text: string;
  run: RunSettings;
}

export interface Chat {
  id: string;
  turns: Turn[];
  /** Shown only while the chat is running. */
  approval?: Approval;
  running: boolean;
  unread: boolean;
  /** An error was set while the user was in another chat, and they haven't opened this one since. */
  errorUnseen: boolean;
  queue: Queued[];
  draft: string;
  /** The message just sent, shown until its turn starts. */
  pending: string | null;
  /** The last thing that went wrong when sending or answering. */
  error: string | null;
  /** True only when a send failed and its text is back in the draft: sending again makes sense. */
  retry: boolean;
  /** Why the view can read this chat but not continue it, when it can't. */
  blockedReason: string | null;
}

export function emptyChat(id: string): Chat {
  return { id, turns: [], running: false, unread: false, errorUnseen: false, queue: [], draft: '', pending: null, error: null, retry: false, blockedReason: null };
}
