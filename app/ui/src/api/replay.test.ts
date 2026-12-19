import { describe, expect, it } from 'vitest';
import type { UiEnvelope } from '../bindings/UiEnvelope';
import { createReplayApi, replaySpecFromUrl } from './replay';
import { parseReplay } from './replayData';

// Playback waits are recorded, not slept, so the tests run at once.
function recordingApi(spec: string | null) {
  const waits: number[] = [];
  const api = createReplayApi({
    spec,
    wait: async (ms) => {
      waits.push(ms);
    },
    mac: false,
  });
  return { api, waits };
}

const tick = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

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

describe('the list of chats in a plain browser', () => {
  it('shows every fixture as a chat, with its goal and turns', async () => {
    const { api } = recordingApi(null);
    const boot = await api.bootstrap();
    expect(boot.replay).toBeNull();
    expect(boot.running).toEqual([]);
    const stream = boot.conversations.find((c) => c.id === 'conv-stream');
    expect(stream).toMatchObject({ turns: 1, workspace_exists: true });
    expect(stream?.title).toMatch(/^Fix the empty-list case/);
  });

  it('opens a stored chat with its stored events only', async () => {
    const { api } = recordingApi(null);
    const view = await api.openConversation('conv-stream');
    expect(view.blocked_reason).toBeNull();
    expect(view.events.every((e: UiEnvelope) => e.seq !== null)).toBe(true);
    expect(view.events.some((e: UiEnvelope) => e.event.type === 'run_closed')).toBe(false);
  });
});

describe('replaying a recorded run live', () => {
  it('attaching plays the run in order, with deltas at the chosen rate', async () => {
    const { api, waits } = recordingApi('stream&rate=50');
    const boot = await api.bootstrap();
    expect(boot.running).toEqual(['conv-stream']);
    const got: UiEnvelope[] = [];
    await api.attachRun('conv-stream', (batch) => got.push(...batch));
    await tick();
    expect(got.at(-1)?.event.type).toBe('run_closed');
    expect(got[0].event.type).toBe('turn_started');
    const deltaWaits = waits.filter((ms) => ms === 1000 / 50);
    expect(deltaWaits.length).toBeGreaterThan(0);
  });

  it('once the run has played, the chat has it stored', async () => {
    const { api } = recordingApi('stream&rate=50');
    await api.bootstrap();
    await api.attachRun('conv-stream', () => {});
    await tick();
    const view = await api.openConversation('conv-stream');
    expect(view.info.turns).toBe(1);
    expect(view.events.at(-1)?.event.type).toBe('ended');
  });

  it('history puts earlier finished turns above the live one, each with its own text', async () => {
    const { api } = recordingApi('stream&rate=50&history=3');
    await api.bootstrap();
    const before = await api.openConversation('conv-stream');
    const goals = before.events
      .filter((e: UiEnvelope) => e.event.type === 'turn_started')
      .map((e: UiEnvelope) => (e.event.type === 'turn_started' ? e.event.goal : ''));
    expect(new Set(goals).size).toBe(3);
    expect(new Set(before.events.map((e: UiEnvelope) => `${e.session}/${e.turn}`)).size).toBe(3);
  });

  it('the live turn after history is numbered after it', async () => {
    const { api } = recordingApi('stream&rate=50&history=2');
    await api.bootstrap();
    const got: UiEnvelope[] = [];
    await api.attachRun('conv-stream', (batch) => got.push(...batch));
    await tick();
    expect(got.every((e) => e.turn === 3)).toBe(true);
  });

  it('stopping cancels the playback and closes the turn unsaved', async () => {
    const { api } = recordingApi('stream&rate=50');
    await api.bootstrap();
    const got: UiEnvelope[] = [];
    const attached = api.attachRun('conv-stream', (batch) => got.push(...batch));
    await api.stopRun('conv-stream');
    await attached;
    await tick();
    expect(got.at(-1)?.event).toEqual({ type: 'run_closed', saved: false });
    expect(got.some((e) => e.event.type === 'ended')).toBe(false);
  });
});

describe('sending in a plain browser', () => {
  it('a new chat gets an id from the send and plays the stream', async () => {
    const { api } = recordingApi(null);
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
});
