// A choice in a pill counts from the moment it is made: for the pill and for the next Send, before its
// save is back. A save that fails puts back what was last saved, and the choice is not saved later.
import { describe, expect, it } from 'vitest';
import { harness, settle, viewOf } from './storeHarness';
import { runDefaults } from './helpers';

describe('a choice holds from the moment it is made', () => {
  it('Send right after narrowing the mode runs with the narrower mode, while the save is still going', async () => {
    const h = harness({ views: { A: viewOf('A') }, slowSave: true, settings: { model: 'm1', mode: 'full-access' } });
    await h.store.start();
    h.store.openChat('A');
    await settle();
    void h.store.saveSettings({ mode: 'workspace-write' });
    expect(h.store.getState().bootstrap?.settings.mode).toBe('workspace-write');
    expect(runDefaults(h.store.getState().bootstrap).mode).toBe('workspace-write');
    void h.store.send('rm old');
    await settle();
    expect(h.sends[0].args.mode).toBe('workspace-write');
  });

  it('a failed save puts back what was last saved, and the failed choice is not saved by the next save', async () => {
    const h = harness({ failFirstSave: true, settings: { model: 'm1', mode: 'workspace-write', theme: 'system' } });
    await h.store.start();
    await h.store.saveSettings({ mode: 'full-access' });
    expect(h.store.getState().settingsError).not.toBeNull();
    expect(h.store.getState().bootstrap?.settings.mode).toBe('workspace-write');
    await h.store.saveSettings({ theme: 'dark' });
    expect(h.calls.saved.at(-1)).toMatchObject({ theme: 'dark', mode: 'workspace-write' });
    expect(h.store.getState().bootstrap?.settings.mode).toBe('workspace-write');
  });
});

describe('a failed send follows its chat', () => {
  it('goes to the chat a starting chat has become, and not to the fresh chat that is gone', async () => {
    const h = harness({});
    await h.store.start();
    h.store.newChat('/work');
    const to = h.store.getState().open;
    void h.store.send('first');
    await settle();
    h.sends[0].resolve({ conversation: 'n1', session: 's1', turn: 1 });
    h.sends[0].onEvents([{ conversation: 'n1', session: 's1', turn: 1, seq: 1, at: 1, event: { type: 'turn_started', goal: 'first', workspace: '/work', model: 'm1', permission_mode: 'workspace-write' } } as never]);
    h.frames.run();
    await settle();
    h.store.failSend(to, 'Nothing answered.');
    expect(h.store.getState().chats.n1?.error).toBe('Nothing answered.');
    expect(h.store.getState().chats.n1?.retry).toBe(true);
  });

  it('the same words again, after the first were dismissed or left unseen, mark the chat as new', async () => {
    const h = harness({ views: { A: viewOf('A'), B: viewOf('B') } });
    await h.store.start();
    h.store.openChat('A');
    await settle();
    h.store.openChat('B');
    await settle();
    h.store.failSend({ kind: 'chat', id: 'A' }, 'Nothing answered.');
    expect(h.store.getState().chats.A.errorUnseen).toBe(true);
    h.store.openChat('A');
    await settle();
    expect(h.store.getState().chats.A.errorUnseen).toBe(false);
    h.store.openChat('B');
    await settle();
    h.store.failSend({ kind: 'chat', id: 'A' }, 'Nothing answered.');
    expect(h.store.getState().chats.A.errorUnseen).toBe(true);
  });

  it('an error that is gone takes its mark with it', async () => {
    const h = harness({ views: { A: viewOf('A'), B: viewOf('B') } });
    await h.store.start();
    h.store.openChat('A');
    await settle();
    h.store.openChat('B');
    await settle();
    h.store.failSend({ kind: 'chat', id: 'A' }, 'x');
    expect(h.store.getState().chats.A.errorUnseen).toBe(true);
    // A send to A that goes out clears its error: the mark goes with it.
    void h.store.send('again', { kind: 'chat', id: 'A' });
    await settle();
    expect(h.store.getState().chats.A.error).toBeNull();
    expect(h.store.getState().chats.A.errorUnseen).toBe(false);
  });
});

describe('an older list read does not undo a newer one', () => {
  it('a slow read that began before a delete does not bring the deleted row back', async () => {
    const h = harness({ listed: ['a', 'b'], holdList: true, views: { b: viewOf('b') } });
    await h.store.start();
    h.store.openChat('b');
    await settle();
    // The read the open asked for is slow (it saw both chats).
    const slow = h.listReads.length - 1;
    expect(slow).toBeGreaterThanOrEqual(0);
    const removing = h.store.remove('a');
    await settle();
    // The delete's own read sees only b, and comes back first; then the slow one.
    h.listReads[h.listReads.length - 1].resolve();
    await removing;
    h.listReads[slow].resolve();
    await settle();
    expect(h.store.getState().list.map((c) => c.id)).toEqual(['b']);
  });
});
