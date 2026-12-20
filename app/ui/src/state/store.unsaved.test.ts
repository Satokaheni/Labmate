import { describe, expect, it } from 'vitest';
import { ended, ev, harness, settle, turnStarted, viewOf } from './storeHarness';

const turn = (id: string, session: string, n: number, status: string | null) => [
  ev(id, turnStarted(`goal ${n}`), { session, turn: n, seq: 1 }),
  ...(status ? [ev(id, ended(status), { session, turn: n, seq: 2 })] : []),
];

describe('a close that says saved', () => {
  it('clears the mark when the chat was read in the instant its turn ended', async () => {
    const view = { ...viewOf('c1', turn('c1', 's1', 1, null)), unsaved: ['s1'] };
    const h = harness({ views: { c1: view }, running: ['c1'] });
    await h.store.start();
    await settle();
    expect(h.store.getState().chats.c1.turns[0].saved).toBe(false);
    h.attaches[0].onEvents([ev('c1', ended('done'), { session: 's1', turn: 1 }), ev('c1', { type: 'run_closed', saved: true }, { session: 's1', turn: 1 })]);
    h.frames.run();
    await settle();
    expect(h.store.getState().chats.c1.turns[0]).toMatchObject({ saved: true, unsavedBy: undefined });
  });
});

describe('turns whose history the model does not have', () => {
  it('a reopened chat marks the sessions the engine lists as unsaved, and only those', async () => {
    const view = { ...viewOf('c1', [...turn('c1', 's1', 1, 'done'), ...turn('c1', 's2', 2, null)]), unsaved: ['s2'] };
    const h = harness({ views: { c1: view } });
    await h.store.start();
    h.store.openChat('c1');
    await settle();
    const turns = h.store.getState().chats.c1.turns;
    expect(turns.map((t) => [t.session, t.saved])).toEqual([['s1', undefined], ['s2', false]]);
  });

  it('a live run that closes unsaved, even with a done ending, gives the queue back instead of sending it', async () => {
    const h = harness({ views: { c1: viewOf('c1') } });
    await h.store.start();
    h.store.openChat('c1');
    await settle();
    void h.store.send('first');
    await settle();
    h.store.queueText('next');
    h.sends[0].onEvents([ev('c1', turnStarted('first')), ev('c1', ended('done')), ev('c1', { type: 'run_closed', saved: false })]);
    h.frames.run();
    await settle();
    expect(h.sends).toHaveLength(1);
    expect(h.store.getState().chats.c1).toMatchObject({ queue: [], draft: 'next' });
    expect(h.store.getState().chats.c1.turns[0].saved).toBe(false);
  });
});
