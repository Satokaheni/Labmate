// Fix round 4: runs and sends that must not be stranded or kept twice, and the store rules the
// earlier suites let through (each test says what it guards).
import { describe, expect, it } from 'vitest';
import type { ConversationView } from '../bindings/ConversationView';
import type { UiEnvelope } from '../bindings/UiEnvelope';
import type { UiEvent } from '../bindings/UiEvent';
import { ev, ended, harness, settle, turnStarted, viewOf } from './storeHarness';

const closed = { type: 'run_closed', saved: true } as const;
const unreadable = (id: string, session = 's1') =>
  viewOf(id, [ev(id, turnStarted(), { session }), ev(id, { type: 'incomplete' }, { session })]);
const reply = (text: string): UiEvent => ({ type: 'model_reply', summary: false, text, reasoning: null, calls: [], answer: null, elapsed_ms: 1, prompt_tokens: 0, completion_tokens: 0, reasoning_tokens: 0 });
const asked = (id = 'a1'): UiEvent => ({ type: 'approval_asked', call_id: id, tool: 'shell', command: 'ls', folder: '/w', covers: null });
const stored = (id: string, event: UiEvent, seq: number, session = 's1'): UiEnvelope => ev(id, event, { session, seq });

describe('a run that has closed is not attached to again', () => {
  it('a reload after the close, with a new run going, does not attach and does not mark the run as stopped', async () => {
    // Guards I-1: the engine refuses the attach (the new run is the one now live), and the refusal used to clear `running`.
    const h = harness({ running: ['c1'], views: { c1: unreadable('c1') }, refuseAttachCalls: [2] });
    await h.store.start();
    await settle();
    h.attaches[0].onEvents([ev('c1', closed, { session: 's1' })]);
    h.frames.run();
    await settle();
    expect(h.store.getState().chats.c1.running).toBe(false);
    void h.store.send('next');
    await settle();
    h.store.openChat('c1');
    await settle();
    expect(h.calls.attachCalls).toBe(1);
    expect(h.store.getState().chats.c1.running).toBe(true);
  });

  it('a refusal that arrives after a reload says nothing about the new run', async () => {
    // Guards the stale-generation return in the attach's catch.
    const h = harness({ running: ['c1'], views: { c1: unreadable('c1') }, holdAttach: true, refuseAttachCalls: [1] });
    const started = h.store.start();
    await settle();
    h.store.openChat('c1');
    await settle();
    h.attachGates[0]();
    await settle();
    h.attachGates[1]?.();
    await started;
    await settle();
    expect(h.store.getState().chats.c1.running).toBe(true);
  });
});

describe('a message that is sent is not kept in the draft too', () => {
  it('a second message sent while a new chat starts leaves the draft empty once it is queued', async () => {
    const h = harness();
    await h.store.start();
    h.store.newChat('/work');
    const first = h.store.send('first');
    // The box has written its draft before it sends.
    h.store.setDraft('second');
    const second = h.store.send('second');
    h.sends[0].resolve({ conversation: 'c7', session: 's7', turn: 1 });
    await first;
    await second;
    await settle();
    expect(h.store.getState().chats.c7).toMatchObject({ draft: '', queue: [expect.objectContaining({ text: 'second' })] });
  });

  it('a message sent to a chat that is still loading leaves the draft empty at once', async () => {
    const h = harness({ listed: ['c1'], manualOpen: true });
    await h.store.start();
    h.store.openChat('c1');
    h.store.setDraft('hello');
    void h.store.send('hello');
    expect(h.store.getState().chats.c1).toMatchObject({ draft: '', pending: 'hello' });
  });

  it('two messages to a chat whose load fails come back in the order they were sent', async () => {
    const h = harness({ listed: ['c1'], failOpens: 2 });
    await h.store.start();
    h.store.openChat('c1');
    await settle();
    void h.store.send('one');
    void h.store.send('two');
    await settle();
    expect(h.store.getState().chats.c1).toMatchObject({ draft: 'one\n\ntwo', queue: [], pending: null });
  });

  it('the line of a message waiting for a load does not go while old turns are read', async () => {
    const h = harness({ listed: ['c1'], manualOpen: true });
    await h.store.start();
    h.store.openChat('c1');
    void h.store.send('hello');
    const seen: Array<string | null> = [];
    h.store.subscribe(() => seen.push(h.store.getState().chats.c1?.pending ?? null));
    h.opens[0].resolve(viewOf('c1', [stored('c1', turnStarted('old'), 1), stored('c1', ended('done'), 2)]));
    await settle();
    expect(seen.length).toBeGreaterThan(0);
    expect(seen).not.toContain(null);
  });
});

describe('opening a chat that could not be read', () => {
  it('clears its unread dot', async () => {
    const h = harness({ running: ['c1', 'c2'], views: { c1: unreadable('c1'), c2: unreadable('c2') } });
    await h.store.start();
    await settle();
    h.attaches[1].onEvents([ev('c2', closed, { session: 's1' })]);
    h.frames.run();
    await settle();
    expect(h.store.getState().chats.c2.unread).toBe(true);
    h.store.openChat('c2');
    expect(h.store.getState().chats.c2.unread).toBe(false);
  });

  it('keeps the queue as well as the draft', async () => {
    const h = harness({ running: ['c1'], views: { c1: unreadable('c1') } });
    await h.store.start();
    await settle();
    h.store.queueText('later');
    h.store.setDraft('typing');
    h.store.openChat('c1');
    expect(h.store.getState().chats.c1).toMatchObject({ queue: [expect.objectContaining({ text: 'later' })], draft: 'typing' });
  });

  it('text streamed before the read is not put after it, for a run started here', async () => {
    // Guards the hold on streamed text: the delta is older than the stored reply the read brings.
    const h = harness({ listed: ['c1'], manualOpen: true });
    await h.store.start();
    h.store.openChat('c1');
    h.opens[0].resolve(unreadable('c1'));
    await settle();
    void h.store.send('go');
    await settle();
    h.sends[0].onEvents([ev('c1', turnStarted('go'), { session: 's2' })]);
    h.frames.run();
    h.store.openChat('c1');
    h.sends[0].onEvents([ev('c1', { type: 'text_delta', text: 'Looking' }, { session: 's2' })]);
    h.frames.run();
    h.opens[1].resolve(viewOf('c1', [stored('c1', turnStarted('go'), 1, 's2'), stored('c1', reply('Looking'), 2, 's2')]));
    await settle();
    const steps = h.store.getState().chats.c1.turns.find((t) => t.session === 's2')!.steps;
    expect(steps).toEqual([{ kind: 'text', text: 'Looking', live: false }]);
    // The next model call lifts the hold.
    h.sends[0].onEvents([ev('c1', { type: 'model_call', summary: false }, { session: 's2', seq: 3 }), ev('c1', { type: 'text_delta', text: 'More' }, { session: 's2' })]);
    h.frames.run();
    expect(h.store.getState().chats.c1.turns.find((t) => t.session === 's2')!.steps.at(-1)).toEqual({ kind: 'text', text: 'More', live: true });
  });

  it('text an attach left in the batch before a reload is not put after the read', async () => {
    const h = harness({ running: ['c1'], views: { c1: unreadable('c1') } });
    await h.store.start();
    await settle();
    h.attaches[0].onEvents([ev('c1', { type: 'text_delta', text: 'stale' }, { session: 's1' })]);
    h.store.openChat('c1');
    await settle();
    h.frames.run();
    await settle();
    expect(JSON.stringify(h.store.getState().chats.c1.turns)).not.toContain('stale');
  });

  it('a question still open for a run started here is kept through the read', async () => {
    const h = harness({ listed: ['c1'], manualOpen: true });
    await h.store.start();
    h.store.openChat('c1');
    h.opens[0].resolve(unreadable('c1'));
    await settle();
    void h.store.send('go');
    await settle();
    h.sends[0].onEvents([ev('c1', turnStarted('go'), { session: 's2' }), ev('c1', asked(), { session: 's2', seq: 2 })]);
    h.frames.run();
    expect(h.store.getState().chats.c1.approval?.callId).toBe('a1');
  });
});

describe('a chat that is attached or answered late', () => {
  it('a refused attach gives the queued text back to the draft', async () => {
    const h = harness({ running: ['c1'], refuseAttach: true, manualOpen: true });
    const started = h.store.start();
    await settle();
    h.store.queueText('later');
    h.opens[0].resolve(viewOf('c1', [stored('c1', turnStarted('old'), 1)]));
    await settle();
    h.opens[1].resolve(viewOf('c1', [stored('c1', turnStarted('old'), 1)]));
    await started;
    await settle();
    expect(h.store.getState().chats.c1).toMatchObject({ queue: [], draft: 'later', running: false });
  });

  it('one click on a running chat attaches once, however long the attach takes', async () => {
    const h = harness({ running: ['c1'], views: { c1: viewOf('c1') }, holdAttach: true });
    const started = h.store.start();
    await settle();
    h.store.openChat('c1');
    await settle();
    expect(h.calls.attachCalls).toBe(1);
    h.attachGates[0]();
    await started;
  });

  it('events of a run that was started here are applied one batch at a time, with one notification each', async () => {
    const h = harness();
    await h.store.start();
    h.store.newChat('/work');
    const sending = h.store.send('first');
    h.sends[0].resolve({ conversation: 'c7', session: 's7', turn: 1 });
    await sending;
    h.sends[0].onEvents([ev('c7', turnStarted('first'), { session: 's7' })]);
    h.frames.run();
    let notes = 0;
    h.store.subscribe(() => notes++);
    h.sends[0].onEvents([ev('c7', { type: 'model_call', summary: false }, { session: 's7' })]);
    h.frames.run();
    expect(notes).toBe(1);
  });

  it('a start answered after its chat was deleted does not bring the chat back', async () => {
    const h = harness({ listed: ['c7'] });
    await h.store.start();
    await h.store.remove('c7');
    h.store.newChat('/work');
    const sending = h.store.send('first');
    h.sends[0].resolve({ conversation: 'c7', session: 's7', turn: 1 });
    await sending;
    await settle();
    expect(h.store.getState().chats.c7).toBeUndefined();
  });
});

describe('typed before the start', () => {
  const typedBeforeStart = async (running: string[]) => {
    const h = harness({ running, settings: { workspace: '/home' }, views: { c1: viewOf('c1') } });
    const started = h.store.start();
    h.store.setDraft('typed early');
    await started;
    await settle();
    return h;
  };

  it('is kept in a new chat when nothing is running', async () => {
    const h = await typedBeforeStart([]);
    expect(Object.values(h.store.getState().fresh)[0]).toMatchObject({ draft: 'typed early', workspace: '/home' });
  });

  it('is kept in a new chat, with the default folder, when a run is live', async () => {
    const h = await typedBeforeStart(['c1']);
    expect(Object.values(h.store.getState().fresh)).toEqual([expect.objectContaining({ draft: 'typed early', workspace: '/home' })]);
  });
});

describe('queueing on a new chat', () => {
  it('sends the text, since there is no run to queue behind', async () => {
    const h = harness();
    await h.store.start();
    h.store.newChat('/work');
    h.store.queueText('go');
    await settle();
    expect(h.sends[0].args.goal).toBe('go');
  });
});

describe('deleting a chat', () => {
  const openC1 = async (opts: Parameters<typeof harness>[0] = {}) => {
    const h = harness({ listed: ['c1'], views: { c1: viewOf('c1') }, ...opts });
    await h.store.start();
    h.store.openChat('c1');
    await settle();
    return h;
  };

  it('is refused while a send is in flight, and nothing is deleted', async () => {
    const h = await openC1();
    void h.store.send('hello');
    await settle();
    await expect(h.store.remove('c1')).rejects.toThrow(/in flight/);
    expect(h.calls.deleted).toEqual([]);
  });

  it('is refused while a message waits for the chat to load', async () => {
    const h = harness({ listed: ['c1'], manualOpen: true });
    await h.store.start();
    h.store.openChat('c1');
    void h.store.send('hello');
    expect(h.store.getState().chats.c1.running).toBe(false);
    await expect(h.store.remove('c1')).rejects.toThrow(/in flight/);
  });

  it('a chat being deleted is not opened', async () => {
    const h = await openC1({ holdDelete: true });
    const deleting = h.store.remove('c1');
    h.store.openChat('c1');
    expect(h.store.getState().open.kind).toBe('fresh');
    h.deletes[0].resolve();
    await deleting;
  });

  it('a failed delete puts the error on the chat and returns the user to it', async () => {
    const h = await openC1({ failDeletes: 1 });
    await expect(h.store.remove('c1')).rejects.toThrow(/could not be deleted/);
    const s = h.store.getState();
    expect(s.open).toEqual({ kind: 'chat', id: 'c1' });
    expect(s.chats.c1.error).toMatch(/could not be deleted/);
  });

  it('a failed delete leaves the user where they are once they have typed in the new chat', async () => {
    const h = await openC1({ holdDelete: true });
    const deleting = h.store.remove('c1');
    h.store.setDraft('typing');
    h.deletes[0].reject(new Error('The chat could not be deleted.'));
    await expect(deleting).rejects.toThrow();
    expect(h.store.getState().open.kind).toBe('fresh');
    expect(h.store.getState().chats.c1.error).toMatch(/could not be deleted/);
  });

  it('a failed delete does not block the chat: it can be opened and deleted again', async () => {
    const h = await openC1({ failDeletes: 1 });
    await expect(h.store.remove('c1')).rejects.toThrow();
    h.store.newChat('/elsewhere');
    h.store.openChat('c1');
    expect(h.store.getState().open).toEqual({ kind: 'chat', id: 'c1' });
    await h.store.remove('c1');
    expect(h.calls.deleted).toEqual(['c1', 'c1']);
  });

  it('a chat deleted while its load is in flight, with an event in its view, does not come back', async () => {
    const h = harness({ listed: ['c2'], manualOpen: true });
    await h.store.start();
    h.store.openChat('c2');
    await settle();
    await h.store.remove('c2');
    h.opens[0].resolve(viewOf('c2', [ev('c2', turnStarted(), { seq: 1 })]) as ConversationView);
    await settle();
    expect(h.store.getState().chats.c2).toBeUndefined();
  });
});

describe('a load that went wrong', () => {
  it('its error is cleared by the next good load', async () => {
    const h = harness({ listed: ['c1'], views: { c1: viewOf('c1') }, failOpens: 1 });
    await h.store.start();
    h.store.openChat('c1');
    await settle();
    expect(h.store.getState().chats.c1.error).not.toBeNull();
    h.store.openChat('c1');
    await settle();
    expect(h.store.getState().chats.c1.error).toBeNull();
  });
});

describe('calls left open', () => {
  it('a call that started and has no result is unfinished once its chat is read and is not running', async () => {
    const call = { id: 'a', name: 'shell', label: 'shell', detail: '', added: null, removed: null, arguments: '{}' };
    const h = harness({
      listed: ['c1'],
      views: { c1: viewOf('c1', [stored('c1', turnStarted(), 1), stored('c1', { ...reply(''), calls: [call] } as UiEvent, 2), stored('c1', { type: 'tool_started', id: 'a', call }, 3)]) },
    });
    await h.store.start();
    h.store.openChat('c1');
    await settle();
    expect(h.store.getState().chats.c1.turns[0].steps.map((s) => (s.kind === 'tool' ? s.state : ''))).toEqual(['unfinished']);
  });
});
