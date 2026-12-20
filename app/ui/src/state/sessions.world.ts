// The shapes and the events of the random-session engine (sessions.engine.ts).
import type { OnEvents } from '../api/types';
import type { UiEnvelope } from '../bindings/UiEnvelope';
import type { UiEvent } from '../bindings/UiEvent';

/** The moves a kind of session turns on. Chances are between 0 and 1. */
export interface Kind {
  fail?: number;
  loadFail?: number;
  incView?: number;
  incLive?: number;
  delFail?: number;
  secondSend?: boolean;
  boot?: boolean;
  del?: boolean;
  stop?: boolean;
  lateStart?: boolean;
  keepDraft?: boolean;
  box?: boolean;
  folder?: boolean;
  steps?: number;
}

export interface Base {
  conversation: string;
  session: string;
  turn: number;
  at: number;
}
export interface Sink {
  q: UiEnvelope[];
  on: OnEvents;
  /** Deltas are dropped until the next model call. */
  gap: boolean;
  /** A catch-up is owed: stored events wait for it. */
  owed: boolean;
  missed: UiEnvelope[];
}
export type Step = UiEnvelope | 'gate';
export interface Run {
  script: Step[];
  sinks: Sink[];
  gate: boolean;
  base: Base;
  stopped?: boolean;
  tell?: () => void;
}
export interface Conv {
  id: string;
  stored: UiEnvelope[];
  run: Run | null;
  turns: number;
  deleted?: boolean;
}

export const started = (goal: string): UiEvent => ({
  type: 'turn_started', goal, workspace: '/w', model: 'm', permission_mode: 'workspace-write',
});
export const ended = (status: string, answer = ''): UiEvent => ({
  type: 'ended', status, answer, elapsed_s: 1, tool_calls: 0, guard_refusals: 0, tokens: 0,
});
export const modelCall: UiEvent = { type: 'model_call', summary: false };
export const reply = (x: Partial<Extract<UiEvent, { type: 'model_reply' }>>): UiEvent => ({
  type: 'model_reply', summary: false, text: '', reasoning: null, calls: [], answer: null, elapsed_ms: 10,
  prompt_tokens: 1, completion_tokens: 1, reasoning_tokens: 0, ...x,
});
export const call = (id: string, name = 'shell') => ({
  id, name, label: name, detail: '', added: null, removed: null, arguments: '{}',
});
export const micro = async () => {
  for (let i = 0; i < 12; i++) await Promise.resolve();
};
