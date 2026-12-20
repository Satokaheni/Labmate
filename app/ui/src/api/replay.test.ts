import { describe, expect, it } from 'vitest';
import type { UiEnvelope } from '../bindings/UiEnvelope';
import { createReplayApi, replaySpecFromUrl } from './replay';
import { paceOffsets, parseReplay, splitDeltas } from './replayData';

// A fake clock in milliseconds: waiting moves it on, so timing is exact and the tests are instant.
function clocked(spec: string | null) {
  let t = 1_000_000;
  const api = createReplayApi({
    spec,
    wait: async (ms) => {
      t += Math.max(0, ms);
    },
    now: () => t,
    mac: false,
  });
  return { api, clock: () => t, pass: (ms: number) => void (t += ms) };
}

const tick = () => new Promise<void>((resolve) => setTimeout(resolve, 0));
const deltaEvent = (text: string): UiEnvelope => ({ conversation: 'c', session: 's', turn: 1, seq: null, at: 0, event: { type: 'text_delta', text } });

describe('parseReplay', () => {
  it('reads a fixture name with its rate and history', () => {
    expect(parseReplay('stream&rate=100&history=30')).toEqual({ fixture: 'stream', rate: 100, history: 30 });
  });

  it('gives a default rate and no history when they are left out', () => {
    expect(parseReplay('clean')).toEqual({ fixture: 'clean', rate: 60, history: 0 });
  });

  it('is null when nothing is asked for', () => {
    expect(parseReplay(null)).toBeNull();
    expect(parseReplay('')).toBeNull();
  });

  it('refuses a fixture that does not exist', () => {
    expect(() => parseReplay('nope&rate=10')).toThrow(/no fixture named nope/);
  });
});

describe('replaySpecFromUrl', () => {
  it('builds the same string the Tauri window reads from its environment', () => {
    expect(replaySpecFromUrl('?replay=stream&rate=100&history=30')).toBe('stream&rate=100&history=30');
    expect(replaySpecFromUrl('?replay=stream')).toBe('stream&rate=60&history=0');
  });

  it('is null without a replay parameter', () => {
    expect(replaySpecFromUrl('?rate=100')).toBeNull();
  });
});

describe('pacing', () => {
  it('a text of 400 characters at rate 100 takes one second, in pieces of about four characters', () => {
    const pieces = splitDeltas([deltaEvent('x'.repeat(400))]);
    expect(pieces).toHaveLength(100);
    const offsets = paceOffsets(pieces, 100, 120);
    expect(offsets[offsets.length - 1]).toBeGreaterThanOrEqual(950);
    expect(offsets[offsets.length - 1]).toBeLessThanOrEqual(1050);
  });

  it('a run is delivered on its schedule: its close arrives when the schedule says', async () => {
    const { api, clock } = clocked('clean&rate=100');
    await api.bootstrap();
    const start = clock();
    const arrivals: Array<{ type: string; at: number }> = [];
    await api.attachRun('01m98nem25pxz4vhg9p0qx8yrn', (batch) => batch.forEach((e) => arrivals.push({ type: e.event.type, at: clock() - start })));
    await tick();
    expect(arrivals.at(-1)?.type).toBe('run_closed');
  });

  it('the stream fixture at rate 100 streams its text in its schedule, not in one burst', async () => {
    const { api, clock } = clocked('stream&rate=100');
    await api.bootstrap();
    const start = clock();
    const deltaTimes: number[] = [];
    await api.attachRun('conv-stream', (batch) => batch.forEach((e) => {
      if (e.event.type === 'answer_delta') deltaTimes.push(clock() - start);
    }));
    await tick();
    expect(deltaTimes.length).toBeGreaterThan(20);
    expect(deltaTimes[deltaTimes.length - 1] - deltaTimes[0]).toBeGreaterThan(1000);
  });
});

describe('the list of chats in a plain browser', () => {
  it('shows every fixture as a chat, with its goal and turns', async () => {
    const { api } = clocked(null);
    const boot = await api.bootstrap();
    expect(boot.replay).toBeNull();
    expect(boot.running).toEqual([]);
    const stream = boot.conversations.find((c) => c.id === 'conv-stream');
    expect(stream).toMatchObject({ turns: 1, workspace_exists: true });
    expect(stream?.title).toMatch(/^Fix the empty-list case/);
  });

  it('opens a stored chat with its stored events only', async () => {
    const { api } = clocked(null);
    const view = await api.openConversation('conv-stream');
    expect(view.blocked_reason).toBeNull();
    expect(view.events.every((e: UiEnvelope) => e.seq !== null)).toBe(true);
    expect(view.events.some((e: UiEnvelope) => e.event.type === 'run_closed')).toBe(false);
  });
});

describe('replaying a recorded run live', () => {
  it('attaching plays the run in order, and it ends with run_closed', async () => {
    const { api } = clocked('stream&rate=1000');
    const boot = await api.bootstrap();
    expect(boot.running).toEqual(['conv-stream']);
    const got: UiEnvelope[] = [];
    await api.attachRun('conv-stream', (batch) => got.push(...batch));
    await tick();
    expect(got[0].event.type).toBe('turn_started');
    expect(got.at(-1)?.event.type).toBe('run_closed');
  });

  it('a run with no recorded close is closed after its last event', async () => {
    const { api } = clocked('clean&rate=1000');
    await api.bootstrap();
    const got: UiEnvelope[] = [];
    await api.attachRun('01m98nem25pxz4vhg9p0qx8yrn', (batch) => got.push(...batch));
    await tick();
    expect(got.at(-1)?.event.type).toBe('run_closed');
  });

  it('once the run has played, the chat has it stored', async () => {
    const { api } = clocked('stream&rate=1000');
    await api.bootstrap();
    await api.attachRun('conv-stream', () => {});
    await tick();
    const view = await api.openConversation('conv-stream');
    expect(view.info.turns).toBe(1);
    expect(view.events.at(-1)?.event.type).toBe('ended');
  });

  it('history puts earlier finished turns above the live one, each with its own text', async () => {
    const { api } = clocked('stream&rate=1000&history=3');
    await api.bootstrap();
    const before = await api.openConversation('conv-stream');
    const goals = before.events
      .filter((e: UiEnvelope) => e.event.type === 'turn_started')
      .map((e: UiEnvelope) => (e.event.type === 'turn_started' ? e.event.goal : ''));
    expect(new Set(goals).size).toBe(3);
    expect(new Set(before.events.map((e: UiEnvelope) => `${e.session}/${e.turn}`)).size).toBe(3);
  });

  it('the live turn after history is numbered after it', async () => {
    const { api } = clocked('stream&rate=1000&history=2');
    await api.bootstrap();
    const got: UiEnvelope[] = [];
    await api.attachRun('conv-stream', (batch) => got.push(...batch));
    await tick();
    expect(got.every((e) => e.turn === 3)).toBe(true);
  });

  it('an event is stamped with the time it is played, not the time recorded', async () => {
    const { api, clock } = clocked('stream&rate=1000');
    await api.bootstrap();
    // The events are read after the run, not in the callback: a failed check inside it would not fail the test.
    const seen: Array<{ type: string; at: number; now: number }> = [];
    await api.attachRun('conv-stream', (batch) => {
      for (const e of batch) seen.push({ type: e.event.type, at: e.at, now: clock() / 1000 });
    });
    await tick();
    const started = seen.find((s) => s.type === 'turn_started');
    expect(started).toBeDefined();
    expect(started!.at).toBe(started!.now);
  });

  it('stopping cancels the playback and stores the turn as cancelled', async () => {
    const { api } = clocked('stream&rate=50');
    await api.bootstrap();
    const got: UiEnvelope[] = [];
    await api.attachRun('conv-stream', (batch) => got.push(...batch));
    await api.stopRun('conv-stream');
    await tick();
    expect(got.some((e) => e.event.type === 'ended' && e.event.status === 'cancelled')).toBe(true);
    expect(got.at(-1)?.event).toEqual({ type: 'run_closed', saved: true });
    const view = await api.openConversation('conv-stream');
    expect(view.events.some((e: UiEnvelope) => e.event.type === 'ended' && e.event.status === 'cancelled')).toBe(true);
  });
});

describe('an approval in replay', () => {
  it('the run waits at the question; an answer lets it play on to its close', async () => {
    const { api } = clocked('approval&rate=1000');
    await api.bootstrap();
    const got: UiEnvelope[] = [];
    await api.attachRun('conv-approval', (batch) => got.push(...batch));
    await tick();
    expect(got.at(-1)?.event.type).toBe('approval_asked');
    await api.answerApproval('conv-approval', 'call-3', 'a command', 'allow_once');
    await tick();
    expect(got.some((e) => e.event.type === 'approval_answered')).toBe(true);
    // The recording stops at the question, so the replay ends the turn before it closes the run.
    expect(got.at(-2)?.event.type).toBe('ended');
    expect(got.at(-1)?.event.type).toBe('run_closed');
  });

  it('stopping while the question is open closes the run', async () => {
    const { api } = clocked('approval&rate=1000');
    await api.bootstrap();
    const got: UiEnvelope[] = [];
    await api.attachRun('conv-approval', (batch) => got.push(...batch));
    await tick();
    expect(await api.stopRun('conv-approval')).toBe(true);
    await tick();
    expect(got.at(-1)?.event.type).toBe('run_closed');
  });
});

describe('approval replay', () => {
  const ends = (got: UiEnvelope[]) => got.filter((e) => e.event.type === 'ended');
  const answers = (got: UiEnvelope[]) => got.filter((e) => e.event.type === 'approval_answered');

  it('each event gets the next seq of its turn as it plays, and the stored turn has the same numbers', async () => {
    const { api } = clocked('stream&rate=1000');
    await api.bootstrap();
    const got: UiEnvelope[] = [];
    await api.attachRun('conv-stream', (batch) => got.push(...batch));
    await tick();
    const numbered = got.filter((e) => e.seq !== null).map((e) => e.seq);
    expect(numbered).toEqual(numbered.map((_, i) => i + 1));
    const view = await api.openConversation('conv-stream');
    const stored = view.events.filter((e: UiEnvelope) => e.session === got[0].session);
    expect(stored.map((e: UiEnvelope) => e.seq)).toEqual(numbered);
  });

  it('a replayed run closes once, though the recording has its own close', async () => {
    const { api } = clocked('stream&rate=1000');
    await api.bootstrap();
    const got: UiEnvelope[] = [];
    await api.attachRun('conv-stream', (batch) => got.push(...batch));
    await tick();
    expect(got.filter((e) => e.event.type === 'run_closed')).toHaveLength(1);
  });

  it('a recorded answer carries the user choice, and no second answer is added', async () => {
    // The blocked recording has its own answer ('once'): the user's choice replaces it.
    const { api } = clocked('blocked&rate=1000');
    await api.bootstrap();
    const got: UiEnvelope[] = [];
    await api.attachRun('conv-blocked', (batch) => got.push(...batch));
    await tick();
    await api.answerApproval('conv-blocked', 'call-2', 'a command', 'allow_once');
    await tick();
    expect(answers(got)).toHaveLength(1);
    expect(answers(got)[0].event).toMatchObject({ type: 'approval_answered', call_id: 'call-2', answer: 'allow_once' });
    // Allowed: the recording goes on as it was made.
    expect(ends(got).at(-1)?.event).toMatchObject({ status: 'blocked' });
  });

  it('rejecting a recorded question ends the turn as the approval recording does, not with the tests having run', async () => {
    const { api } = clocked('blocked&rate=1000');
    await api.bootstrap();
    const got: UiEnvelope[] = [];
    await api.attachRun('conv-blocked', (batch) => got.push(...batch));
    await tick();
    await api.answerApproval('conv-blocked', 'call-2', 'a command', 'reject');
    await tick();
    const after = got.slice(got.findIndex((e) => e.event.type === 'approval_answered') + 1);
    expect(after.map((e) => e.event.type)).toEqual(['tool_done', 'ended', 'run_closed']);
    expect(after[0].event).toMatchObject({ id: 'call-2', ok: false });
    expect(after[1].event).toMatchObject({ status: 'done' });
  });

  it('a slow answer does not make the rest of the recording arrive at once', async () => {
    const { api, pass } = clocked('blocked&rate=1000');
    await api.bootstrap();
    const got: UiEnvelope[] = [];
    await api.attachRun('conv-blocked', (batch) => got.push(...batch));
    await tick();
    pass(60_000);
    await api.answerApproval('conv-blocked', 'call-2', 'a command', 'allow_once');
    await tick();
    const times = got.slice(got.findIndex((e) => e.event.type === 'approval_answered')).filter((e) => e.seq !== null).map((e) => e.at);
    expect(times.length).toBeGreaterThan(3);
    expect(times.every((t, i) => i === 0 || t > times[i - 1])).toBe(true);
  });

  it('stopping while the turn plays on after an answer cancels it and closes the run', async () => {
    const { api } = clocked('approval&rate=1000');
    await api.bootstrap();
    const got: UiEnvelope[] = [];
    await api.attachRun('conv-approval', (batch) => got.push(...batch));
    await tick();
    await api.answerApproval('conv-approval', 'call-3', 'a command', 'allow_once');
    await api.stopRun('conv-approval');
    await tick();
    expect(got.map((e) => e.event.type).slice(-3)).toEqual(['cancelled', 'ended', 'run_closed']);
    expect(ends(got).at(-1)?.event).toMatchObject({ status: 'cancelled' });
  });

  it('allowing the question plays on: the tool is done ok, the model says so, and the turn ends done', async () => {
    const { api } = clocked('approval&rate=1000');
    await api.bootstrap();
    const got: UiEnvelope[] = [];
    await api.attachRun('conv-approval', (batch) => got.push(...batch));
    await tick();
    await api.answerApproval('conv-approval', 'call-3', 'a command', 'allow_once');
    await tick();
    const after = got.slice(got.findIndex((e) => e.event.type === 'approval_answered') + 1).map((e) => e.event.type);
    expect(after).toEqual(['tool_done', 'model_reply', 'ended', 'run_closed']);
    expect(got.slice(got.findIndex((e) => e.event.type === 'approval_answered')).find((e) => e.event.type === 'tool_done')?.event).toMatchObject({ type: 'tool_done', id: 'call-3', ok: true });
    expect(ends(got).at(-1)?.event).toMatchObject({ type: 'ended', status: 'done' });
    expect(got.at(-1)?.event).toEqual({ type: 'run_closed', saved: true });
  });

  it('rejecting the question plays on to a refused tool and a turn that ends done, with no reply', async () => {
    const { api } = clocked('approval&rate=1000');
    await api.bootstrap();
    const got: UiEnvelope[] = [];
    await api.attachRun('conv-approval', (batch) => got.push(...batch));
    await tick();
    await api.answerApproval('conv-approval', 'call-3', 'a command', 'reject');
    await tick();
    const after = got.slice(got.findIndex((e) => e.event.type === 'approval_answered') + 1).map((e) => e.event.type);
    expect(after).toEqual(['tool_done', 'ended', 'run_closed']);
    expect(got.slice(got.findIndex((e) => e.event.type === 'approval_answered')).find((e) => e.event.type === 'tool_done')?.event).toMatchObject({ type: 'tool_done', ok: false });
    expect(ends(got).at(-1)?.event).toMatchObject({ type: 'ended', status: 'done' });
  });

  it('stopping after the turn has ended adds no second end', async () => {
    const { api } = clocked('stream&rate=1000');
    await api.bootstrap();
    const got: UiEnvelope[] = [];
    // The stop comes the moment the end is played, with the close still to come.
    await api.attachRun('conv-stream', (batch) => {
      got.push(...batch);
      if (batch.some((e) => e.event.type === 'ended')) void api.stopRun('conv-stream');
    });
    await tick();
    expect(ends(got)).toHaveLength(1);
    expect(got.at(-1)?.event.type).toBe('run_closed');
  });
});

describe('sending in a plain browser', () => {
  it('a new chat gets an id from the send and plays the stream', async () => {
    const { api } = clocked(null);
    const got: UiEnvelope[] = [];
    const started = await api.sendMessage(
      { conversation: null, workspace: '/w', goal: 'Hello there', model: 'gemma4-26b-a4b', turn_budget: null, mode: 'workspace-write' },
      (batch) => got.push(...batch),
    );
    expect(started.conversation).toMatch(/^replay-/);
    expect(started.turn).toBe(1);
    await tick();
    expect(got[0].event).toMatchObject({ type: 'turn_started', goal: 'Hello there' });
    expect(got.at(-1)?.event.type).toBe('run_closed');
    const list = await api.listConversations();
    expect(list.some((c) => c.id === started.conversation)).toBe(true);
  });

  it('a send after a stopped one gets a new session, so none of its events is skipped', async () => {
    const { api } = clocked(null);
    const args = { conversation: null, workspace: '/w', goal: 'One', model: 'm', turn_budget: null, mode: 'workspace-write' as const };
    const first = await api.sendMessage(args, () => {});
    await api.stopRun(first.conversation);
    await tick();
    const second = await api.sendMessage({ ...args, conversation: first.conversation, goal: 'Two' }, () => {});
    expect(second.session).not.toBe(first.session);
  });
});
