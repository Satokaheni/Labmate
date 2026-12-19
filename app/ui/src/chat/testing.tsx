// Helpers for the chat tests: a chat built from typed events, and a view wrapped in an engine.
import { render } from '@testing-library/react';
import type { ReactElement } from 'react';
import { vi } from 'vitest';
import { ApiProvider } from '../api/context';
import type { Api } from '../api/types';
import type { UiEnvelope } from '../bindings/UiEnvelope';
import type { UiEvent } from '../bindings/UiEvent';
import { apply } from '../state/reducer';
import { emptyChat, type Chat } from '../state/types';

/** Wraps events in envelopes for one turn, the way a live run sends them. */
export function envelopes(events: UiEvent[], turn = 1, at = Date.now() / 1000): UiEnvelope[] {
  return events.map((event, i) => ({ conversation: 'c1', session: 's1', turn, seq: null, at: at + i * 0.01, event }));
}

export function chatOf(events: UiEnvelope[], patch: Partial<Chat> = {}): Chat {
  return { ...apply(emptyChat('c1'), events), ...patch };
}

export function turnStarted(goal = 'Fix it.'): UiEvent {
  return { type: 'turn_started', goal, workspace: '/work', model: 'gemma', permission_mode: 'workspace-write' };
}

/** Renders under an engine whose `openLink` is a spy. */
export function withApi(ui: ReactElement) {
  const openLink = vi.fn(async () => {});
  const api = { openLink } as unknown as Api;
  const wrap = (node: ReactElement) => <ApiProvider api={api}>{node}</ApiProvider>;
  const result = render(wrap(ui));
  return { openLink, ...result, rerender: (node: ReactElement) => result.rerender(wrap(node)) };
}
