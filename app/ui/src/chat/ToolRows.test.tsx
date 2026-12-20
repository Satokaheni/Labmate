// @vitest-environment jsdom
// Tool rows: what a call is doing, what it did, what a command's facts say, and what a waiting call wants.
import { cleanup, fireEvent, screen, within } from '@testing-library/react';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Facts } from '../bindings/Facts';
import type { Approval, Chat } from '../state/types';
import { TurnView } from './TurnView';
import { chatOf, envelopes, turnStarted, withApi } from './testing';

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

/** The one turn of a chat, rendered on its own. */
function renderTurn(chat: Chat, running = false, approval?: Approval) {
  return withApi(<TurnView turn={chat.turns[chat.turns.length - 1]} running={running} approval={approval} />);
}

function textOf(el: HTMLElement) {
  return el.textContent ?? '';
}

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
    // The reducer makes this state for a call that started and never finished; the row must draw it.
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

  it('shows the command detail as the engine gives it, its ellipsis included', () => {
    const chat = chatOf(
      envelopes([
        turnStarted(),
        { type: 'tool_started', id: 'm1', call: { id: 'm1', name: 'shell', label: 'Ran', detail: 'python3 -c " …', added: null, removed: null, arguments: '{}' } },
        { type: 'tool_done', id: 'm1', ok: true, duration_ms: 0, preview: '1', chars: 1, cut: false, facts: { exit_code: 0, timed_out: false, tests_total: null, tests_failed: null, results: null } },
      ]),
    );
    const { container } = renderTurn(chat);
    const row = container.querySelector('[data-row="tool"]') as HTMLElement;
    expect(textOf(row)).toContain('python3 -c " …');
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


describe('command outcomes', () => {
  function commandChat(name: string, label: string, detail: string, facts: Partial<Facts>, ok: boolean) {
    const f: Facts = { exit_code: null, timed_out: false, tests_total: null, tests_failed: null, results: null, ...facts };
    return chatOf(
      envelopes([
        turnStarted(),
        { type: 'tool_started', id: 'k1', call: { id: 'k1', name, label, detail, added: null, removed: null, arguments: '{}' } },
        { type: 'tool_done', id: 'k1', ok, duration_ms: 0, preview: '', chars: 0, cut: false, facts: f },
      ]),
    );
  }

  it('a command that exits non-zero is red with its exit code, though the engine reported ok', () => {
    const { container } = renderTurn(commandChat('shell', 'Ran', 'cargo build', { exit_code: 101 }, true));
    const row = container.querySelector('[data-row="tool"]') as HTMLElement;
    expect(row.querySelector('[data-dot="error"]')).not.toBeNull();
    expect(textOf(row)).toContain('Ran');
    expect(textOf(row)).toContain('· exit 101');
  });

  it('a command that timed out is red and says it timed out', () => {
    const { container } = renderTurn(commandChat('shell', 'Ran', 'cargo test', { timed_out: true }, false));
    const row = container.querySelector('[data-row="tool"]') as HTMLElement;
    expect(row.querySelector('[data-dot="error"]')).not.toBeNull();
    expect(textOf(row)).toContain('· timed out');
  });

  it('tests that did not compile say no tests ran, not that 0 passed', () => {
    const { container } = renderTurn(commandChat('run_tests', 'Ran tests', 'calc', { exit_code: 101, tests_total: 0, tests_failed: 0 }, true));
    const row = container.querySelector('[data-row="tool"]') as HTMLElement;
    expect(textOf(row)).toContain('· no tests ran · exit 101');
    expect(textOf(row)).not.toContain('0 passed');
  });

  it('a call waiting for approval is the waiting dot, not a spinner, and says what it wants', () => {
    const chat = commandChat('shell', 'Ran', 'cargo test -p calc', {}, true);
    const turn = { ...chat.turns[0], steps: chat.turns[0].steps.map((st) => (st.kind === 'tool' ? { ...st, state: 'running' as const } : st)) };
    const approval = { callId: 'k1', tool: 'shell', command: 'cargo test -p calc', folder: '/w', covers: null };
    const { container } = withApi(<TurnView turn={turn} running approval={approval} />);
    const row = container.querySelector('[data-row="tool"]') as HTMLElement;
    expect(row.querySelector('[data-dot="waiting"]')).not.toBeNull();
    expect(row.querySelector('[data-dot="running"]')).toBeNull();
    expect(textOf(row)).toContain('Wants to run');
    expect(textOf(row)).not.toContain('Running');
  });

  it('a failed edit says it could not edit, and does not show counts for an edit that did not happen', () => {
    const chat = chatOf(
      envelopes([
        turnStarted(),
        { type: 'tool_started', id: 'f1', call: { id: 'f1', name: 'edit_file', label: 'Edited', detail: 'a.py', added: 3, removed: 1, arguments: '{}' } },
        { type: 'tool_done', id: 'f1', ok: false, duration_ms: 0, preview: 'no match', chars: 8, cut: false, facts: { exit_code: null, timed_out: false, tests_total: null, tests_failed: null, results: null } },
      ]),
    );
    const { container } = renderTurn(chat);
    const row = container.querySelector('[data-row="tool"]') as HTMLElement;
    expect(textOf(row)).toContain("Couldn't edit");
    expect(textOf(row)).not.toContain('+3');
  });

  it('a command that never ran says not run, with its plain verb, not the running form', () => {
    const turn = {
      ...chatOf(envelopes([turnStarted()])).turns[0],
      steps: [{ kind: 'tool' as const, id: 's1', call: { id: 's1', name: 'shell', label: 'Ran', detail: 'cargo test', added: null, removed: null, arguments: '{}' }, state: 'skipped' as const }],
    };
    const { container } = withApi(<TurnView turn={turn} running={false} />);
    const row = container.querySelector('[data-row="tool"]') as HTMLElement;
    expect(textOf(row)).toContain('Run');
    expect(textOf(row)).toContain('not run');
    expect(textOf(row)).not.toContain('Running');
  });

  it('a search that is still running says so in the present tense', () => {
    const chat = chatOf(
      envelopes([turnStarted(), { type: 'tool_started', id: 'g1', call: { id: 'g1', name: 'grep', label: 'Searched', detail: 'TODO', added: null, removed: null, arguments: '{}' } }]),
    );
    const { container } = renderTurn(chat, true);
    const row = container.querySelector('[data-row="tool"]') as HTMLElement;
    expect(textOf(row)).toContain('Searching');
    expect(textOf(row)).not.toContain('Searched');
  });
});


describe('permission refusals', () => {
  it('says a read-only refusal is not allowed in read-only mode', () => {
    const chat = chatOf(envelopes([turnStarted(), { type: 'guard', guard: 'permission', action: 'deny', message: 'Read-only mode.' }]));
    const { container } = renderTurn(chat);
    expect(textOf(container.querySelector('[data-row="guard"]') as HTMLElement)).toContain('Not allowed in read-only mode');
  });
});


describe('the rows of a turn stay in the same place', () => {
  it('the turn view has no content-visibility, so no row is laid out lazily', () => {
    const source = readFileSync(resolve(process.cwd(), 'src/chat/TurnView.module.css'), 'utf8');
    expect(source).not.toContain('content-visibility');
  });
});

describe('the words of rows that are not finished', () => {
  const editCall = { id: 'e9', name: 'edit_file', label: 'Edited', detail: 'a.py', added: 3, removed: 1, arguments: '{}' };

  it('an edit that waits for approval shows its counts', () => {
    const chat = chatOf(envelopes([turnStarted(), { type: 'tool_started', id: 'e9', call: editCall }]));
    const approval: Approval = { callId: 'e9', tool: 'edit_file', command: 'a.py', folder: '.', covers: '' };
    const { container } = renderTurn(chat, true, approval);
    const row = container.querySelector('[data-row="tool"]') as HTMLElement;
    expect(textOf(row)).toContain('Wants to edit');
    expect(textOf(row)).toContain('+3');
    expect(textOf(row)).toContain('−1');
  });

  it('an edit that is running shows its counts', () => {
    const chat = chatOf(envelopes([turnStarted(), { type: 'tool_started', id: 'e9', call: editCall }]));
    const { container } = renderTurn(chat, true);
    const row = container.querySelector('[data-row="tool"]') as HTMLElement;
    expect(textOf(row)).toContain('Editing');
    expect(textOf(row)).toContain('+3');
  });

  it('an edit that never ran shows no counts, only not run', () => {
    const chat = chatOf(
      envelopes([turnStarted(), { type: 'model_reply', summary: false, text: '', reasoning: null, calls: [{ id: 'n1', name: 'edit_file', label: 'Edited', detail: 'a.py', added: 3, removed: 1, arguments: '{}' }], answer: null, elapsed_ms: 10, prompt_tokens: 1, completion_tokens: 1, reasoning_tokens: 0 }, { type: 'ended', status: 'blocked', answer: '', elapsed_s: 1, tool_calls: 0, guard_refusals: 0, tokens: 2 }]),
    );
    const { container } = renderTurn(chat);
    const row = container.querySelector('[data-row="tool"]') as HTMLElement;
    expect(textOf(row)).toContain('not run');
    expect(textOf(row)).not.toContain('+3');
  });

  it('a finished call that shares the waiting call id does not say Wants to run', () => {
    const chat = chatOf(
      envelopes([
        turnStarted(),
        { type: 'tool_started', id: 'x', call: { id: 'x', name: 'shell', label: 'Ran', detail: 'ls', added: null, removed: null, arguments: '{}' } },
        { type: 'tool_done', id: 'x', ok: true, duration_ms: 0, preview: '', chars: 0, cut: false, facts: { exit_code: 0, timed_out: false, tests_total: null, tests_failed: null, results: null } },
      ]),
    );
    const approval: Approval = { callId: 'x', tool: 'shell', command: 'ls', folder: '.', covers: '' };
    const { container } = renderTurn(chat, true, approval);
    const row = container.querySelector('[data-row="tool"]') as HTMLElement;
    expect(textOf(row)).not.toContain('Wants to run');
    expect(textOf(row)).toContain('Ran');
  });
});
