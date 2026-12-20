import { describe, expect, it } from 'vitest';
import type { UiEnvelope } from '../bindings/UiEnvelope';
import type { UiEvent } from '../bindings/UiEvent';
import type { CallView } from '../bindings/CallView';
import { apply } from './reducer';
import { emptyChat, type Chat } from './types';

const ENV = { conversation: 'c1', session: 's1', turn: 1 };

function env(event: UiEvent, extra: Partial<UiEnvelope> = {}): UiEnvelope {
  return { ...ENV, seq: null, at: 1000, event, ...extra };
}

function stored(event: UiEvent, seq: number, extra: Partial<UiEnvelope> = {}): UiEnvelope {
  return env(event, { seq, ...extra });
}

function call(id: string, name: string): CallView {
  return { id, name, label: `${name} label`, detail: '', added: null, removed: null, arguments: '{}' };
}

const started = (extra: Partial<UiEvent> = {}) =>
  ({ type: 'turn_started', goal: 'Fix it', workspace: '/w', model: 'm1', permission_mode: 'workspace-write', ...extra }) as UiEvent;

const reply = (extra: Record<string, unknown> = {}) =>
  ({
    type: 'model_reply',
    summary: false,
    text: '',
    reasoning: null,
    calls: [],
    answer: null,
    elapsed_ms: 1000,
    prompt_tokens: 0,
    completion_tokens: 0,
    reasoning_tokens: 0,
    ...extra,
  }) as UiEvent;

const turnOf = (chat: Chat, i = 0) => chat.turns[i];

describe('turn_started', () => {
  it('creates the turn with its goal, model and start time', () => {
    const chat = apply(emptyChat('c1'), [env(started(), { at: 1700 })]);
    expect(chat.turns).toHaveLength(1);
    expect(turnOf(chat)).toMatchObject({ session: 's1', turn: 1, goal: 'Fix it', model: 'm1', startedAt: 1700 });
  });

  it('resets a turn it has already seen, so an attach can replay it', () => {
    const chat = apply(emptyChat('c1'), [
      env(started()),
      stored(reply({ text: 'old' }), 2),
      env(started()),
    ]);
    expect(chat.turns).toHaveLength(1);
    expect(turnOf(chat).steps).toEqual([]);
  });
});

describe('streamed steps and the reply that replaces them', () => {
  it('builds live think and text steps, and the reply replaces them with stored ones', () => {
    const live = apply(emptyChat('c1'), [
      env(started()),
      env({ type: 'reasoning_delta', text: 'a' }),
      env({ type: 'reasoning_delta', text: 'b' }),
      env({ type: 'text_delta', text: 'x' }),
    ]);
    expect(turnOf(live).steps).toEqual([
      { kind: 'think', text: 'ab', live: true },
      { kind: 'text', text: 'x', live: true },
    ]);

    const done = apply(live, [stored(reply({ reasoning: 'ab', text: 'x', elapsed_ms: 2500 }), 2)]);
    expect(turnOf(done).steps).toEqual([
      // The reply also holds text, so its 2.5 s is not the reasoning's alone: no time on the row.
      { kind: 'think', text: 'ab', live: false },
      { kind: 'text', text: 'x', live: false },
    ]);
  });

  it('a reply records its speed and prompt size on the turn', () => {
    const chat = apply(emptyChat('c1'), [
      env(started()),
      stored(reply({ elapsed_ms: 2000, prompt_tokens: 300, completion_tokens: 50 }), 2),
    ]);
    expect(turnOf(chat).lastCall).toEqual({ tokensPerSecond: 25, promptTokens: 300 });
  });

  it('a reply with no time gives a speed of zero, not a division by zero', () => {
    const chat = apply(emptyChat('c1'), [
      env(started()),
      stored(reply({ elapsed_ms: 0, completion_tokens: 50 }), 2),
    ]);
    expect(turnOf(chat).lastCall?.tokensPerSecond).toBe(0);
  });

  it('a call being drafted shows a drafting row, and the reply replaces it with the real calls', () => {
    const drafting = apply(emptyChat('c1'), [
      env(started()),
      env({ type: 'call_drafted', index: 0, name: 'read_file' }),
    ]);
    expect(turnOf(drafting).steps).toEqual([
      expect.objectContaining({ kind: 'tool', id: 'draft-0', state: 'drafting' }),
    ]);

    const replied = apply(drafting, [stored(reply({ calls: [call('c1', 'read_file')] }), 2)]);
    expect(turnOf(replied).steps).toEqual([
      expect.objectContaining({ kind: 'tool', id: 'c1', state: 'waiting' }),
    ]);
  });

  it('finish is drafted as an answer, not as a row, and its deltas fill the answer', () => {
    const chat = apply(emptyChat('c1'), [
      env(started()),
      env({ type: 'call_drafted', index: 0, name: 'finish' }),
      env({ type: 'answer_delta', text: 'Hi' }),
    ]);
    expect(turnOf(chat).steps).toEqual([]);
    expect(turnOf(chat)).toMatchObject({ answer: 'Hi', answering: true });
  });

  it('finish is never a row, in a reply or in its tool events', () => {
    const chat = apply(emptyChat('c1'), [
      env(started()),
      stored(reply({ calls: [call('f1', 'finish')], answer: 'Done.' }), 2),
      stored({ type: 'tool_started', id: 'f1', call: call('f1', 'finish') }, 3),
      stored({ type: 'tool_done', id: 'f1', ok: true, duration_ms: 1, preview: '', chars: 0, cut: false, facts: { exit_code: null, timed_out: false, tests_total: null, tests_failed: null, results: null } }, 4),
    ]);
    expect(turnOf(chat).steps.filter((s) => s.kind === 'tool')).toEqual([]);
    expect(turnOf(chat)).toMatchObject({ answer: 'Done.', answering: false });
  });

  it('a reply with a finish answer sets the answer', () => {
    const chat = apply(emptyChat('c1'), [
      env(started()),
      stored(reply({ answer: 'Done.' }), 2),
    ]);
    expect(turnOf(chat).answer).toBe('Done.');
  });
});

describe('tool rows', () => {
  it('a tool start moves its row to running, and its done event finishes it', () => {
    const facts = { exit_code: 1, timed_out: false, tests_total: 6, tests_failed: 2, results: null };
    const chat = apply(emptyChat('c1'), [
      env(started()),
      stored(reply({ calls: [call('c1', 'run_tests')] }), 2),
      stored({ type: 'tool_started', id: 'c1', call: call('c1', 'run_tests') }, 3),
      stored({ type: 'tool_done', id: 'c1', ok: false, duration_ms: 12, preview: 'boom', chars: 4, cut: false, facts }, 4),
    ]);
    expect(turnOf(chat).steps).toEqual([
      expect.objectContaining({
        kind: 'tool',
        id: 'c1',
        state: 'error',
        ms: 12,
        preview: 'boom',
        chars: 4,
        cut: false,
        facts,
      }),
    ]);
  });

  it('a tool start with no row adds one', () => {
    const chat = apply(emptyChat('c1'), [
      env(started()),
      stored({ type: 'tool_started', id: 'c9', call: call('c9', 'shell') }, 2),
    ]);
    expect(turnOf(chat).steps).toEqual([expect.objectContaining({ kind: 'tool', id: 'c9', state: 'running' })]);
  });
});

describe('restarted', () => {
  it('drops the failed attempt: its streamed steps and its answer', () => {
    const chat = apply(emptyChat('c1'), [
      env(started()),
      env({ type: 'text_delta', text: 'bad' }),
      env({ type: 'answer_delta', text: 'bad answer' }),
      env({ type: 'restarted' }),
    ]);
    expect(turnOf(chat)).toMatchObject({ steps: [], answer: '', answering: false });
  });
});

describe('guards', () => {
  it('a refusal after a finish moves the streamed answer into the guard row and clears the answer', () => {
    const chat = apply(emptyChat('c1'), [
      env(started()),
      stored(reply({ answer: 'Done.' }), 2),
      stored({ type: 'guard', guard: 'verification', action: 'refuse', message: 'Run the tests first.' }, 3),
    ]);
    expect(turnOf(chat).answer).toBe('');
    expect(turnOf(chat).steps).toEqual([
      { kind: 'guard', guard: 'verification', action: 'refuse', message: 'Run the tests first.', draft: 'Done.' },
    ]);
  });
});

describe('ended', () => {
  const ended = (extra: Record<string, unknown> = {}) =>
    ({
      type: 'ended',
      status: 'done',
      answer: 'Done.',
      elapsed_s: 3.5,
      tool_calls: 4,
      guard_refusals: 1,
      tokens: 900,
      ...extra,
    }) as UiEvent;

  it('sets the answer and the end, and drops the last text step when it says the same', () => {
    const chat = apply(emptyChat('c1'), [
      env(started()),
      stored(reply({ text: 'Done.' }), 2),
      stored(ended(), 3),
    ]);
    expect(turnOf(chat).answer).toBe('Done.');
    expect(turnOf(chat).steps.filter((s) => s.kind === 'text')).toEqual([]);
    expect(turnOf(chat).end).toEqual({ status: 'done', elapsedS: 3.5, toolCalls: 4, guardRefusals: 0, tokens: 900 });
    // The engine's number for refusals is not used: no row here says refused, so none is counted.
  });

  it('keeps a last text step that says something else', () => {
    const chat = apply(emptyChat('c1'), [
      env(started()),
      stored(reply({ text: 'Checking the file.' }), 2),
      stored(ended(), 3),
    ]);
    expect(turnOf(chat).steps).toEqual([{ kind: 'text', text: 'Checking the file.', live: false }]);
  });

  it('drops streamed steps that never got a reply, so a failed call leaves none behind', () => {
    const chat = apply(emptyChat('c1'), [
      env(started()),
      env({ type: 'text_delta', text: 'partial' }),
      stored(ended({ status: 'model_error', answer: 'failed' }), 2),
    ]);
    expect(turnOf(chat).steps).toEqual([]);
    expect(turnOf(chat).end?.status).toBe('model_error');
  });

  it('a turn with no ended event has no end', () => {
    const chat = apply(emptyChat('c1'), [env(started()), stored(reply({ text: 'x' }), 2)]);
    expect(turnOf(chat).end).toBeUndefined();
  });
});

describe('approvals', () => {
  const asked = stored({ type: 'approval_asked', call_id: 'a1', tool: 'shell', command: 'rm -rf x', folder: '/w', covers: null }, 2);

  it('the approval card appears only while the chat is running', () => {
    const idle = apply(emptyChat('c1'), [env(started()), asked]);
    expect(idle.approval).toBeUndefined();

    const running = apply({ ...emptyChat('c1'), running: true }, [env(started()), asked]);
    expect(running.approval).toEqual({ callId: 'a1', tool: 'shell', command: 'rm -rf x', folder: '/w', covers: null });
  });

  it('an answer to the open question clears the card', () => {
    const running = apply({ ...emptyChat('c1'), running: true }, [env(started()), asked]);
    const answered = apply(running, [stored({ type: 'approval_answered', call_id: 'a1', answer: 'once', waited_ms: 10 }, 3)]);
    expect(answered.approval).toBeUndefined();
  });

  it('run_closed ends the run, drops the card and records whether the turn was saved', () => {
    const running = apply({ ...emptyChat('c1'), running: true }, [env(started()), asked]);
    const closed = apply(running, [env({ type: 'run_closed', saved: true })]);
    expect(closed).toMatchObject({ running: false, approval: undefined });
    expect(turnOf(closed).saved).toBe(true);
  });

  it('run_closed clears a pending message that never started', () => {
    const pending = { ...emptyChat('c1'), running: true, pending: 'Hello' };
    expect(apply(pending, [env({ type: 'run_closed', saved: false })]).pending).toBeNull();
  });
});

describe('notes and incomplete turns', () => {
  it('compaction and a budget stop each add a note step', () => {
    const chat = apply(emptyChat('c1'), [
      env(started()),
      stored({ type: 'compacted', stage: 'trim' }, 2),
      stored({ type: 'budget', reason: 'deadline' }, 3),
    ]);
    expect(turnOf(chat).steps).toEqual([
      { kind: 'note', text: 'Older tool results trimmed to make room' },
      { kind: 'note', text: 'Stopped: the time limit was reached' },
    ]);
  });

  it('incomplete marks its turn, creating the turn if the store could not give it', () => {
    const chat = apply(emptyChat('c1'), [env({ type: 'incomplete' }, { session: 's9', turn: 2 })]);
    expect(chat.turns).toEqual([
      expect.objectContaining({ session: 's9', turn: 2, incomplete: true }),
    ]);
  });
});

describe('the rest of the chat', () => {
  it('a finished turn keeps its object when a later turn changes', () => {
    const first = apply(emptyChat('c1'), [env(started()), stored(reply({ text: 'a' }), 2)]);
    const second = apply(first, [env(started(), { session: 's2', turn: 2 })]);
    expect(second.turns[0]).toBe(first.turns[0]);
  });

  it('an unknown event type changes nothing', () => {
    const chat = emptyChat('c1');
    const unknown = { ...env(started()), event: { type: 'from_a_future_build' } } as unknown as UiEnvelope;
    expect(apply(chat, [unknown])).toBe(chat);
  });
});

describe('waiting calls, and calls that never start', () => {
  it('a call the reply lists is waiting until its start event moves it to running', () => {
    const chat = apply(emptyChat('c1'), [
      env(started()),
      stored(reply({ calls: [call('c1', 'read_file'), call('c2', 'shell')] }), 2),
      stored({ type: 'tool_started', id: 'c1', call: call('c1', 'read_file') }, 3),
    ]);
    expect(turnOf(chat).steps.map((s) => (s.kind === 'tool' ? s.state : ''))).toEqual(['running', 'waiting']);
  });

  it('calls still waiting or running when the turn ends are skipped, so none reads running for good', () => {
    const chat = apply(emptyChat('c1'), [
      env(started()),
      stored(reply({ calls: [call('c1', 'shell'), call('c2', 'shell'), call('c3', 'shell')] }), 2),
      stored({ type: 'tool_started', id: 'c1', call: call('c1', 'shell') }, 3),
      stored({ type: 'tool_done', id: 'c1', ok: false, duration_ms: 1, preview: '', chars: 0, cut: true, facts: { exit_code: null, timed_out: false, tests_total: null, tests_failed: null, results: null } }, 4),
      stored({ type: 'ended', status: 'cancelled', answer: '', elapsed_s: 1, tool_calls: 1, guard_refusals: 0, tokens: 0 }, 5),
    ]);
    expect(turnOf(chat).steps.map((s) => (s.kind === 'tool' ? s.state : ''))).toEqual(['error', 'skipped', 'skipped']);
  });

  it('a tool start with the same id moves the first row still waiting, so each row is started once', () => {
    const chat = apply(emptyChat('c1'), [
      env(started()),
      stored(reply({ calls: [call('x', 'shell')] }), 2),
      stored(reply({ calls: [call('x', 'shell')] }), 3),
      stored({ type: 'tool_started', id: 'x', call: call('x', 'shell') }, 4),
    ]);
    expect(turnOf(chat).steps.map((s) => (s.kind === 'tool' ? s.state : ''))).toEqual(['running', 'waiting']);
  });
});

describe('guards that are not refusals, and the answer', () => {
  it('a guard that is not a refusal or a block leaves the streamed answer where it is', () => {
    const chat = apply(emptyChat('c1'), [
      env(started()),
      stored(reply({ answer: 'Done.' }), 2),
      stored({ type: 'guard', guard: 'scope', action: 'note', message: 'Outside the folder.' }, 3),
    ]);
    expect(turnOf(chat).answer).toBe('Done.');
    expect(turnOf(chat).steps).toEqual([{ kind: 'guard', guard: 'scope', action: 'note', message: 'Outside the folder.' }]);
  });

  it('a block takes the finish answer as a refused draft', () => {
    const chat = apply(emptyChat('c1'), [
      env(started()),
      stored(reply({ answer: 'Done.' }), 2),
      stored({ type: 'guard', guard: 'scope', action: 'block', message: 'No.' }, 3),
    ]);
    expect(turnOf(chat)).toMatchObject({ answer: '' });
    expect(turnOf(chat).steps).toEqual([
      { kind: 'guard', guard: 'scope', action: 'block', message: 'No.', draft: 'Done.' },
    ]);
  });

  it('a cancel clears a half-streamed answer', () => {
    const chat = apply(emptyChat('c1'), [
      env(started()),
      env({ type: 'answer_delta', text: 'half' }),
      stored({ type: 'cancelled' }, 2),
    ]);
    expect(turnOf(chat)).toMatchObject({ answer: '', answering: false });
  });

  it('a budget stop drops live text that no reply will replace', () => {
    const chat = apply(emptyChat('c1'), [
      env(started()),
      env({ type: 'text_delta', text: 'partial' }),
      stored({ type: 'budget', reason: 'deadline' }, 2),
    ]);
    expect(turnOf(chat).steps.filter((s) => s.kind === 'text')).toEqual([]);
  });
});

describe('notes in the words Task 7 uses', () => {
  it.each([
    [{ type: 'compacted', stage: 'summary' }, 'Earlier steps summarised to make room'],
    [{ type: 'compacted', stage: 'overflow' }, "The request was too long for the model's limit, so earlier steps were condensed"],
    [{ type: 'budget', reason: 'iteration budget of 40 model calls used up' }, 'Stopped: the limit of 40 model calls was reached'],
    [{ type: 'budget', reason: 'something new' }, 'something new'],
  ])('%o reads as its note', (event, text) => {
    const chat = apply(emptyChat('c1'), [env(started()), stored(event as UiEvent, 2)]);
    expect(turnOf(chat).steps).toEqual([{ kind: 'note', text }]);
  });
});

describe('a stale card and an older close', () => {
  it('an unanswered card from an earlier turn is gone when a new turn starts', () => {
    const asked = stored({ type: 'approval_asked', call_id: 'old', tool: 'shell', command: 'x', folder: '/w', covers: null }, 2);
    const running = apply({ ...emptyChat('c1'), running: true }, [env(started()), asked]);
    expect(apply(running, [env(started(), { session: 's2', turn: 2 })]).approval).toBeUndefined();
  });

  it('a close for an older turn leaves the newer run running and its card alone', () => {
    const chat = apply({ ...emptyChat('c1'), running: true }, [
      env(started()),
      env(started(), { session: 's2', turn: 2 }),
      env({ type: 'run_closed', saved: true }, { session: 's2', turn: 2 }),
    ]);
    expect(chat.running).toBe(false);
    const older = apply({ ...emptyChat('c1'), running: true }, [
      env(started()),
      env(started(), { session: 's2', turn: 2 }),
    ]);
    const closedOld = apply(older, [env({ type: 'run_closed', saved: true }, { session: 's1', turn: 1 })]);
    expect(closedOld.running).toBe(true);
    expect(closedOld.turns[0].saved).toBe(true);
  });

  it('a close while a newer send is pending leaves running and pending alone', () => {
    // The newer send is pending after the older turn started, as the store does it.
    const started1 = apply({ ...emptyChat('c1'), running: true }, [env(started())]);
    const chat = apply({ ...started1, pending: 'next' }, [env({ type: 'run_closed', saved: true })]);
    expect(chat).toMatchObject({ running: true, pending: 'next' });
  });
});

describe('round 3 reducer rules', () => {
  const asked = stored({ type: 'approval_asked', call_id: 'a1', tool: 'shell', command: 'rm -rf x', folder: '/w', covers: null }, 2);

  it('an ended turn clears the approval card left open', () => {
    const chat = apply({ ...emptyChat('c1'), running: true }, [env(started()), asked]);
    expect(chat.approval).toBeDefined();
    const done = apply(chat, [env({ type: 'ended', status: 'cancelled', answer: '', elapsed_s: 1, tool_calls: 0, guard_refusals: 0, tokens: 0 })]);
    expect(done.approval).toBeUndefined();
  });

  it('a call still waiting when the next turn starts is skipped, and one that started is unfinished', () => {
    const chat = apply(emptyChat('c1'), [
      env(started()),
      stored(reply({ calls: [call('a', 'shell'), call('b', 'shell')] }), 2),
      stored({ type: 'tool_started', id: 'a', call: call('a', 'shell') }, 3),
      env(started({ goal: 'next' }), { turn: 2 }),
    ]);
    const first = chat.turns[0];
    expect(first.steps.map((s) => (s.kind === 'tool' ? s.state : ''))).toEqual(['unfinished', 'skipped']);
  });

  it('a budget stop drops a half-streamed finish answer', () => {
    const chat = apply(emptyChat('c1'), [
      env(started()),
      env({ type: 'call_drafted', index: 0, name: 'finish' }),
      env({ type: 'answer_delta', text: 'half an ans' }),
      stored({ type: 'budget', reason: 'turns' }, 3),
    ]);
    expect(chat.turns[0].answer).toBe('');
    expect(chat.turns[0].answering).toBe(false);
  });

  it('a run that closes settles its open calls: one that started is unfinished, one that never did is skipped', () => {
    const chat = apply(emptyChat('c1'), [
      env(started()),
      stored(reply({ calls: [call('a', 'shell'), call('b', 'shell')] }), 2),
      stored({ type: 'tool_started', id: 'a', call: call('a', 'shell') }, 3),
      env({ type: 'run_closed', saved: false }),
    ]);
    expect(chat.turns[0].steps.map((s) => (s.kind === 'tool' ? s.state : ''))).toEqual(['unfinished', 'skipped']);
  });

  it('two calls with one id each keep their own result', () => {
    const done = (preview: string): UiEvent => ({ type: 'tool_done', id: 'a', ok: true, duration_ms: 1, preview, chars: 0, cut: false, facts: {} as never });
    const chat = apply(emptyChat('c1'), [
      env(started()),
      stored(reply({ calls: [call('a', 'shell'), call('a', 'shell')] }), 2),
      stored({ type: 'tool_started', id: 'a', call: call('a', 'shell') }, 3),
      stored({ type: 'tool_started', id: 'a', call: call('a', 'shell') }, 4),
      stored(done('first'), 5),
      stored(done('second'), 6),
    ]);
    expect(chat.turns[0].steps.map((s) => (s.kind === 'tool' ? [s.state, s.preview] : null))).toEqual([['ok', 'first'], ['ok', 'second']]);
  });
});
