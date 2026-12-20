// A chat that is not running and has more turns in the list than it shows is read again, when it
// is opened and after the list is read. The draft and the queue stay.
import { describe, expect, it } from 'vitest';
import { ended, ev, harness, settle, turnStarted, viewOf } from './storeHarness';

const turn = (n: number, status: string | null = 'done') => [
  ev('c1', turnStarted(`goal ${n}`), { session: `s${n}`, turn: n, seq: 1 }),
  ...(status ? [ev('c1', ended(status), { session: `s${n}`, turn: n, seq: 2 })] : []),
];

function setup() {
  const views = { c1: viewOf('c1', turn(1)) };
  const h = harness({ views, listed: ['c1'] });
  h.boot.conversations[0].turns = 1;
  return { h, views };
}

describe('a chat continued somewhere else', () => {
  it('is read again when it is opened, and the new turns show; the draft and the queue stay', async () => {
    const { h, views } = setup();
    await h.store.start();
    h.store.openChat('c1');
    await settle();
    expect(h.store.getState().chats.c1.turns).toHaveLength(1);
    h.store.newChat('/w');
    // The command line continued the chat while the user was elsewhere.
    views.c1 = viewOf('c1', [...turn(1), ...turn(2)]);
    h.boot.conversations[0].turns = 2;
    h.store.openChat('c1');
    h.store.setDraft('typing here');
    await settle();
    await settle();
    const chat = h.store.getState().chats.c1;
    expect(chat.turns.map((t) => t.turn)).toEqual([1, 2]);
    expect(chat.draft).toBe('typing here');
  });

  it('is read again after the list is read, even while open', async () => {
    const { h, views } = setup();
    await h.store.start();
    h.store.openChat('c1');
    await settle();
    views.c1 = viewOf('c1', [...turn(1), ...turn(2)]);
    h.boot.conversations[0].turns = 2;
    await h.store.refreshList();
    await settle();
    expect(h.store.getState().chats.c1.turns).toHaveLength(2);
  });

  it('is not read again when the list has nothing new', async () => {
    const { h } = setup();
    await h.store.start();
    h.store.openChat('c1');
    await settle();
    let reads = 0;
    const open = h.store.getState();
    void open;
    h.store.openChat('c1');
    await settle();
    await h.store.refreshList();
    await settle();
    reads = h.calls.lists;
    expect(reads).toBeGreaterThan(0);
    expect(h.opensCount()).toBe(1);
  });

  it('a chat that is running is left alone', async () => {
    const views = { c1: viewOf('c1', turn(1, null)) };
    const h = harness({ running: ['c1'], views });
    await h.store.start();
    await settle();
    h.boot.conversations[0].turns = 5;
    await h.store.refreshList();
    await settle();
    expect(h.opensCount()).toBe(1);
  });

  it('the cut-off mark of a turn from another process goes once the turn has ended and the list is read', async () => {
    const views = { c1: { ...viewOf('c1', turn(1, null)), unsaved: ['s1'] } };
    const h = harness({ views, listed: ['c1'] });
    h.boot.conversations[0].turns = 1;
    await h.store.start();
    h.store.openChat('c1');
    await settle();
    expect(h.store.getState().chats.c1.turns[0]).toMatchObject({ saved: false });
    // The command line's turn ends: same turn number, so the list's count has not moved.
    views.c1 = { ...viewOf('c1', turn(1, 'done')), unsaved: [] };
    await h.store.refreshList();
    await settle();
    const t = h.store.getState().chats.c1.turns[0];
    expect(t.saved).toBeUndefined();
    expect(t.end?.status).toBe('done');
  });
});

describe('a turn of another process that was cut off, seen on a second read', () => {
  it('has no call still spinning, as after a first read', async () => {
    const views: Record<string, ReturnType<typeof viewOf>> = { c1: viewOf('c1', turn(1)) };
    const h = harness({ views, listed: ['c1'] });
    h.boot.conversations[0].turns = 1;
    await h.store.start();
    h.store.openChat('c1');
    await settle();
    const cut = [
      ev('c1', turnStarted('goal 2'), { session: 's2', turn: 2, seq: 1 }),
      ev('c1', { type: 'tool_started', id: 'k', call: { id: 'k', name: 'shell', label: 'shell', detail: 'ls', added: null, removed: null, arguments: '{}' } } as never, { session: 's2', turn: 2, seq: 2 }),
    ];
    views.c1 = { ...viewOf('c1', [...turn(1), ...cut]), unsaved: ['s2'] };
    h.boot.conversations[0].turns = 2;
    await h.store.refreshList();
    await settle();
    const t = h.store.getState().chats.c1.turns.find((x) => x.turn === 2)!;
    expect(t.steps.filter((s) => s.kind === 'tool' && (s.state === 'running' || s.state === 'waiting'))).toEqual([]);
  });
});
