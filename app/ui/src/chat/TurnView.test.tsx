// @vitest-environment jsdom
import { act, cleanup, fireEvent, screen, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fixture } from '../state/testing';
import type { Approval } from '../state/types';
import { TurnView } from './TurnView';
import { chatOf, envelopes, turnStarted, withApi } from './testing';
import type { UiEvent } from '../bindings/UiEvent';
import type { Chat } from '../state/types';

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

/** The one turn of a chat, rendered on its own. */
function renderTurn(chat: Chat, running = false, approval?: Approval) {
  return withApi(<TurnView turn={chat.turns[chat.turns.length - 1]} running={running} approval={approval} />);
}

function endedRun(ended: Partial<Extract<UiEvent, { type: 'ended' }>>, extra: UiEvent[] = []) {
  const base: Extract<UiEvent, { type: 'ended' }> = {
    type: 'ended',
    status: 'done',
    answer: 'All done.',
    elapsed_s: 41,
    tool_calls: 5,
    guard_refusals: 0,
    tokens: 18200,
    ...ended,
  };
  return chatOf(envelopes([turnStarted(), ...extra, base]));
}

function textOf(el: HTMLElement) {
  return el.textContent ?? '';
}

describe('end lines', () => {
  it('reads the done line from a finished run', () => {
    const { container } = renderTurn(chatOf(envelopes(fixture('clean').map((e) => e.event))));
    const end = container.querySelector('[data-row="end"]') as HTMLElement;
    expect(textOf(end)).toBe('Done in 30s · 7 tool calls · 17.9k tokens');
  });

  it('counts guard refusals only when there were some', () => {
    const { container } = renderTurn(chatOf(envelopes(fixture('guard').map((e) => e.event))));
    const end = container.querySelector('[data-row="end"]') as HTMLElement;
    expect(textOf(end)).toBe('Done in 31s · 13 tool calls · 1 guard refusal · 31.7k tokens');
  });

  it('says tool call in the singular for one', () => {
    const chat = endedRun({ tool_calls: 1, guard_refusals: 0, tokens: 500, elapsed_s: 3 });
    const { container } = renderTurn(chat);
    expect(textOf(container.querySelector('[data-row="end"]') as HTMLElement)).toBe('Done in 3s · 1 tool call · 500 tokens');
  });

  it('reads minutes as minutes and seconds', () => {
    const chat = endedRun({ elapsed_s: 125, tool_calls: 2, tokens: 1000 });
    const { container } = renderTurn(chat);
    expect(textOf(container.querySelector('[data-row="end"]') as HTMLElement)).toBe('Done in 2m 5s · 2 tool calls · 1.0k tokens');
  });

  it('shows Blocked with the harness text under it, after the end line', () => {
    renderTurn(chatOf(fixture('blocked')));
    const end = screen.getByText(/^Blocked in/);
    expect(textOf(end)).toBe('Blocked in 10m 3s · 2 tool calls · 4.7k tokens');
    const text = screen.getByText('Stopped: deadline. Last actions: read_file ok, run_tests ok.');
    expect(end.compareDocumentPosition(text) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it('shows Model error with the server message in mono', () => {
    const { container } = renderTurn(chatOf(fixture('model_error')));
    expect(screen.getByText(/^Model error in/)).toBeTruthy();
    const message = screen.getByText(/model request failed after 3 attempts/);
    expect(message.tagName).toBe('PRE');
    expect(container.querySelector('[data-row="end"]')).not.toBeNull();
  });

  it('shows only Stopped for a cancelled run', () => {
    const chat = chatOf(
      envelopes([turnStarted(), { type: 'cancelled' }, { type: 'ended', status: 'cancelled', answer: '', elapsed_s: 4, tool_calls: 0, guard_refusals: 0, tokens: 100 }]),
    );
    const { container } = renderTurn(chat);
    expect(textOf(container.querySelector('[data-row="end"]') as HTMLElement)).toBe('Stopped');
  });

  it('says No end recorded for a turn that is not running and has no end', () => {
    const chat = chatOf(envelopes([turnStarted(), { type: 'model_call', summary: false }]));
    const { container } = renderTurn(chat, false);
    expect(textOf(container.querySelector('[data-row="end"]') as HTMLElement)).toBe('No end recorded');
  });

  it('shows no end line while the turn runs', () => {
    const chat = chatOf(envelopes([turnStarted(), { type: 'model_call', summary: false }]));
    const { container } = renderTurn(chat, true);
    expect(container.querySelector('[data-row="end"]')).toBeNull();
  });
});

describe('tool rows', () => {
  function toolChat(facts: Partial<{ tests_total: number; tests_failed: number }>, label: string, detail: string, extra: Partial<{ added: number; removed: number }> = {}) {
    return chatOf(
      envelopes([
        turnStarted(),
        { type: 'tool_started', id: 't1', call: { id: 't1', name: 'run_tests', label, detail, added: extra.added ?? null, removed: extra.removed ?? null, arguments: '{}' } },
        {
          type: 'tool_done',
          id: 't1',
          ok: true,
          duration_ms: 900,
          preview: '',
          chars: 0,
          cut: false,
          facts: { exit_code: 0, timed_out: false, tests_total: facts.tests_total ?? null, tests_failed: facts.tests_failed ?? null, results: null },
        },
      ]),
    );
  }

  it('reads a passing test run as the number that passed', () => {
    const { container } = renderTurn(toolChat({ tests_total: 4, tests_failed: 0 }, 'Ran tests', 'pytest'));
    const row = container.querySelector('[data-row="tool"]') as HTMLElement;
    expect(textOf(row)).toContain('Ran tests');
    expect(textOf(row)).toContain('4 passed');
  });

  it('reads a failing test run as the number that failed', () => {
    const { container } = renderTurn(toolChat({ tests_total: 6, tests_failed: 2 }, 'Ran tests', 'calc'));
    expect(textOf(container.querySelector('[data-row="tool"]') as HTMLElement)).toContain('2 of 6 failed');
  });

  it('reads an edit with its line counts', () => {
    const chat = chatOf(
      envelopes([
        turnStarted(),
        { type: 'tool_started', id: 'e1', call: { id: 'e1', name: 'edit_file', label: 'Edited', detail: 'ab_buggy.py', added: 1, removed: 1, arguments: '{}' } },
        { type: 'tool_done', id: 'e1', ok: true, duration_ms: 0, preview: 'replaced 1 occurrence', chars: 22, cut: false, facts: { exit_code: null, timed_out: false, tests_total: null, tests_failed: null, results: null } },
      ]),
    );
    const { container } = renderTurn(chat);
    const row = container.querySelector('[data-row="tool"]') as HTMLElement;
    expect(textOf(row)).toContain('Edited');
    expect(textOf(row)).toContain('ab_buggy.py');
    expect(textOf(row)).toContain('+1 −1');
  });

  it('gives a row that has not run the words not run, with a hollow dot', () => {
    const chat = chatOf(
      envelopes([turnStarted(), { type: 'model_reply', summary: false, text: '', reasoning: null, calls: [{ id: 'w1', name: 'read_file', label: 'Read', detail: 'a.py', added: null, removed: null, arguments: '{}' }], answer: null, elapsed_ms: 10, prompt_tokens: 1, completion_tokens: 1, reasoning_tokens: 0 }, { type: 'ended', status: 'blocked', answer: '', elapsed_s: 1, tool_calls: 0, guard_refusals: 0, tokens: 2 }]),
    );
    const { container } = renderTurn(chat);
    const row = container.querySelector('[data-row="tool"]') as HTMLElement;
    expect(textOf(row)).toContain('not run');
    expect(row.querySelector('[data-dot="skipped"]')).not.toBeNull();
  });

  it('says no result recorded for a call that started and was never finished', () => {
    const call = { id: 'u1', name: 'run_tests', label: 'Ran tests', detail: 'calc', added: null, removed: null, arguments: '{}' };
    // The reducer does not make this state yet; the row must still draw it.
    const turn = { ...chatOf(envelopes([turnStarted()])).turns[0], steps: [{ kind: 'tool' as const, id: 'u1', call, state: 'unfinished' as never }] };
    const { container } = withApi(<TurnView turn={turn} running={false} />);
    const row = container.querySelector('[data-row="tool"]') as HTMLElement;
    expect(textOf(row)).toContain('no result recorded');
    expect(row.querySelector('[data-dot="skipped"]')).not.toBeNull();
  });

  it('shows a state this build does not know as it is, with a hollow dot', () => {
    const call = { id: 'x1', name: 'read_file', label: 'Read', detail: 'a.py', added: null, removed: null, arguments: '{}' };
    const turn = { ...chatOf(envelopes([turnStarted()])).turns[0], steps: [{ kind: 'tool' as const, id: 'x1', call, state: 'paused' as never }] };
    const { container } = withApi(<TurnView turn={turn} running={false} />);
    const row = container.querySelector('[data-row="tool"]') as HTMLElement;
    expect(textOf(row)).toContain('paused');
    expect(row.querySelector('[data-dot="skipped"]')).not.toBeNull();
  });

  it('puts the state in its accessible name, not only in colour', () => {
    const { container } = renderTurn(toolChat({ tests_total: 6, tests_failed: 2 }, 'Ran tests', 'calc'));
    const row = container.querySelector('[data-row="tool"]') as HTMLElement;
    expect(within(row).getByText('failed')).toBeTruthy();
  });

  it('unfolds to the arguments and the preview, and says when the preview was cut', () => {
    const preview = 'x'.repeat(4000);
    const chat = chatOf(
      envelopes([
        turnStarted(),
        { type: 'tool_started', id: 'r1', call: { id: 'r1', name: 'read_file', label: 'Read', detail: 'big.txt', added: null, removed: null, arguments: '{"path":"big.txt"}' } },
        { type: 'tool_done', id: 'r1', ok: true, duration_ms: 0, preview, chars: 182400, cut: true, facts: { exit_code: null, timed_out: false, tests_total: null, tests_failed: null, results: null } },
      ]),
    );
    renderTurn(chat);
    const button = screen.getByRole('button', { name: /Read big\.txt/ });
    expect(button.getAttribute('aria-expanded')).toBe('false');
    fireEvent.click(button);
    expect(button.getAttribute('aria-expanded')).toBe('true');
    expect(screen.getByText('{"path":"big.txt"}')).toBeTruthy();
    expect(screen.getByText('Cut: showing 4,000 of 182,400 characters')).toBeTruthy();
  });
});

describe('tool details', () => {
  it('leaves out an edit count that is zero on both sides', () => {
    const chat = chatOf(
      envelopes([
        turnStarted(),
        { type: 'tool_started', id: 'z1', call: { id: 'z1', name: 'edit_file', label: 'Edited', detail: 'a.py', added: 0, removed: 0, arguments: '{}' } },
        { type: 'tool_done', id: 'z1', ok: true, duration_ms: 0, preview: 'ok', chars: 2, cut: false, facts: { exit_code: null, timed_out: false, tests_total: null, tests_failed: null, results: null } },
      ]),
    );
    const { container } = renderTurn(chat);
    const row = container.querySelector('[data-row="tool"]') as HTMLElement;
    expect(textOf(row)).not.toContain('+0');
    expect(textOf(row)).toContain('Edited');
  });

  it('shows the first line of a multi-line command, with an ellipsis when more follow', () => {
    const chat = chatOf(
      envelopes([
        turnStarted(),
        { type: 'tool_started', id: 'm1', call: { id: 'm1', name: 'shell', label: 'Ran', detail: 'python3 -c "\nimport os\nprint(1)"', added: null, removed: null, arguments: '{}' } },
        { type: 'tool_done', id: 'm1', ok: true, duration_ms: 0, preview: '1', chars: 1, cut: false, facts: { exit_code: 0, timed_out: false, tests_total: null, tests_failed: null, results: null } },
      ]),
    );
    const { container } = renderTurn(chat);
    const row = container.querySelector('[data-row="tool"]') as HTMLElement;
    expect(textOf(row)).toContain('python3 -c " …');
    expect(textOf(row)).not.toContain('import os');
  });

  it('says the workspace in words when a listing is of the folder itself', () => {
    const chat = chatOf(
      envelopes([
        turnStarted(),
        { type: 'tool_started', id: 'l1', call: { id: 'l1', name: 'list_dir', label: 'Listed', detail: '.', added: null, removed: null, arguments: '{}' } },
        { type: 'tool_done', id: 'l1', ok: true, duration_ms: 0, preview: 'a.py', chars: 4, cut: false, facts: { exit_code: null, timed_out: false, tests_total: null, tests_failed: null, results: null } },
      ]),
    );
    const { container } = renderTurn(chat);
    const row = container.querySelector('[data-row="tool"]') as HTMLElement;
    expect(textOf(row)).toContain('Listed');
    expect(screen.getByText('the workspace')).toBeTruthy();
    expect(row.querySelector('code')).toBeNull();
  });
});

describe('guard lead', () => {
  it('draws a short lead ending in a colon in the warning colour, in bold', () => {
    const chat = chatOf(envelopes([turnStarted(), { type: 'guard', guard: 'verification', action: 'refuse', message: 'Not yet: code changed since the last passing test run. Run the tests, then finish.' }]));
    const { container } = renderTurn(chat);
    const lead = container.querySelector('[data-row="guard-note"] strong') as HTMLElement;
    expect(lead).not.toBeNull();
    expect(lead.textContent).toBe('Not yet:');
    expect(textOf(container.querySelector('[data-row="guard-note"]') as HTMLElement)).toContain('code changed since the last passing test run.');
  });

  it('leaves a message without a lead as it is', () => {
    const chat = chatOf(envelopes([turnStarted(), { type: 'guard', guard: 'scope', action: 'deny', message: 'Outside the workspace.' }]));
    const { container } = renderTurn(chat);
    expect(container.querySelector('[data-row="guard-note"] strong')).toBeNull();
  });
});

describe('think rows', () => {
  it('shows one line of the reasoning, its time, and the full text on click', () => {
    const chat = chatOf(
      envelopes([turnStarted(), { type: 'reasoning_delta', text: 'The request names stats.py, so I read it first.' }, { type: 'model_reply', summary: false, text: '', reasoning: 'The request names stats.py, so I read it first.', calls: [], answer: null, elapsed_ms: 4000, prompt_tokens: 1, completion_tokens: 1, reasoning_tokens: 1 }]),
    );
    const { container } = renderTurn(chat);
    const button = screen.getByRole('button', { name: /Think/ });
    expect(button.getAttribute('aria-expanded')).toBe('false');
    expect(textOf(button)).toContain('4s');
    expect(container.querySelector('.think-full')).toBeNull();
    fireEvent.click(button);
    expect(button.getAttribute('aria-expanded')).toBe('true');
    expect(screen.getByText('The request names stats.py, so I read it first.', { selector: 'div' })).toBeTruthy();
  });
});

describe('guard rows', () => {
  it('says a refused finish in words, with its message as the amber note', () => {
    const { container } = renderTurn(chatOf(fixture('guard')));
    expect(screen.getByText('Finish sent back by the verification guard')).toBeTruthy();
    const note = container.querySelector('[data-row="guard-note"]') as HTMLElement;
    expect(textOf(note)).toContain('Not finished: you edited test_ab_buggy.py');
  });

  it('folds the refused draft under the row', () => {
    const chat = chatOf(
      envelopes([turnStarted(), { type: 'answer_delta', text: 'The mean is fixed.' }, { type: 'guard', guard: 'verification', action: 'refuse', message: 'Run the tests first.' }]),
    );
    renderTurn(chat);
    expect(screen.queryByText('The mean is fixed.')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Draft answer' }));
    expect(screen.getByText('The mean is fixed.')).toBeTruthy();
  });

  it('says a refused edit by the guard name', () => {
    const chat = chatOf(envelopes([turnStarted(), { type: 'guard', guard: 'scope', action: 'deny', message: 'Outside the workspace.' }]));
    renderTurn(chat);
    expect(screen.getByText('Edit refused by the scope guard')).toBeTruthy();
    expect(screen.getByText('Outside the workspace.')).toBeTruthy();
  });

  it('says repeated calls were noticed, and a stop for them', () => {
    const nudge = chatOf(envelopes([turnStarted(), { type: 'guard', guard: 'loop', action: 'nudge', message: 'Try a different call.' }]));
    const { unmount } = renderTurn(nudge);
    expect(screen.getByText('Repeated calls noticed')).toBeTruthy();
    unmount();
    const stop = chatOf(envelopes([turnStarted(), { type: 'guard', guard: 'loop', action: 'stop', message: 'Same call again.' }]));
    renderTurn(stop);
    expect(screen.getByText('Stopped for repeating the same call')).toBeTruthy();
  });
});

describe('notes', () => {
  it('says what compaction and the budget did, in plain words', () => {
    const chat = chatOf(envelopes([turnStarted(), { type: 'compacted', stage: 'trim' }, { type: 'budget', reason: 'deadline' }]));
    renderTurn(chat);
    expect(screen.getByText('Older tool results trimmed to make room')).toBeTruthy();
    expect(screen.getByText('Stopped: the time limit was reached')).toBeTruthy();
  });

  it('says part of the turn could not be read', () => {
    const chat = chatOf(envelopes([turnStarted(), { type: 'incomplete' }]));
    renderTurn(chat);
    expect(screen.getByText("Some of this turn couldn't be read. Reopen the chat.")).toBeTruthy();
  });
});

describe('the running line', () => {
  it('ticks the elapsed time once a second', () => {
    vi.useFakeTimers({ now: new Date('2026-12-19T12:00:00Z') });
    const startedAt = Date.now() / 1000;
    const chat = chatOf(envelopes([turnStarted(), { type: 'model_call', summary: false }], 1, startedAt));
    const { container } = renderTurn(chat, true);
    const line = container.querySelector('[data-row="running"]') as HTMLElement;
    expect(textOf(line)).toBe('Working · <1s');
    act(() => {
      vi.advanceTimersByTime(3000);
    });
    expect(textOf(line)).toBe('Working · 3s');
  });

  it('reads Writing the answer while answer text streams', () => {
    const chat = chatOf(envelopes([turnStarted(), { type: 'answer_delta', text: 'Partly' }]));
    const { container } = renderTurn(chat, true);
    expect(textOf(container.querySelector('[data-row="running"]') as HTMLElement)).toContain('Writing the answer');
  });

  it('reads Waiting for your answer, with no clock, while an approval waits', () => {
    const chat = chatOf(envelopes([turnStarted(), { type: 'model_call', summary: false }]));
    const approval: Approval = { callId: 'c', tool: 'shell', command: 'cargo test', folder: '/w', covers: 'cargo' };
    const { container } = renderTurn(chat, true, approval);
    const line = container.querySelector('[data-row="running"]') as HTMLElement;
    expect(textOf(line)).toBe('Waiting for your answer');
  });
});

describe('the order of a turn', () => {
  it('shows the bubble, the steps in order, the answer, then the end line', () => {
    const { container } = renderTurn(chatOf(fixture('stream')));
    const bubble = container.querySelector('[data-row="user"]') as HTMLElement;
    const tool = container.querySelector('[data-row="tool"]') as HTMLElement;
    const answer = container.querySelector('[data-row="answer"]') as HTMLElement;
    const end = container.querySelector('[data-row="end"]') as HTMLElement;
    const follows = (a: Element, b: Element) => (a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING) !== 0;
    expect(follows(bubble, tool)).toBe(true);
    expect(follows(tool, answer)).toBe(true);
    expect(follows(answer, end)).toBe(true);
  });

  it('shows the goal as a bubble', () => {
    renderTurn(chatOf(envelopes([turnStarted('Fix the empty-list case.')])));
    expect(screen.getByText('Fix the empty-list case.')).toBeTruthy();
  });
});
