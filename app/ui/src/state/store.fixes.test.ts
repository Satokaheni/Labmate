import { describe, expect, it } from 'vitest';
import { ev, ended, harness, settle, turnStarted, viewOf } from './storeHarness';

describe('a fresh chat the user leaves', () => {
  const tokenOf = (open: unknown) => (open as { token: number }).token;

  it('keeps its chat when the user leaves before the start is answered, and its events still arrive', async () => {
    const h = harness();
    await h.store.start();
    h.store.newChat('/work');
    const sending = h.store.send('first');
    h.store.newChat('/other');
    h.sends[0].resolve({ conversation: 'c7', session: 's7', turn: 1 });
    await sending;
    await settle();
    const s = h.store.getState();
    expect(s.chats.c7).toMatchObject({ running: true, pending: 'first' });
    expect(s.open).toMatchObject({ kind: 'fresh' });
    h.sends[0].onEvents([ev('c7', turnStarted('first'), { session: 's7' })]);
    h.frames.run();
    expect(h.store.getState().chats.c7.turns).toHaveLength(1);
  });

  it('a run that closes while the user is elsewhere is unread, and its chat is kept', async () => {
    const h = harness();
    await h.store.start();
    h.store.newChat('/work');
    void h.store.send('first');
    await settle();
    h.store.newChat('/other');
    h.sends[0].resolve({ conversation: 'c8', session: 's8', turn: 1 });
    await settle();
    h.sends[0].onEvents([ev('c8', turnStarted('first'), { session: 's8' }), ev('c8', ended('done'), { session: 's8' }), ev('c8', { type: 'run_closed', saved: true }, { session: 's8' })]);
    h.frames.run();
    await settle();
    expect(h.store.getState().chats.c8).toMatchObject({ running: false, unread: true });
  });

  it('a failed start writes the text and the error to its own fresh chat, and the open chat does not move', async () => {
    const h = harness({ running: [], views: { c1: viewOf('c1') } });
    await h.store.start();
    h.store.openChat('c1');
    await settle();
    h.store.newChat('/work');
    const token = tokenOf(h.store.getState().open);
    const sending = h.store.send('Hello');
    h.store.openChat('c1');
    h.sends[0].reject(new Error("Labmate couldn't start this chat."));
    await sending;
    const s = h.store.getState();
    expect(s.open).toEqual({ kind: 'chat', id: 'c1' });
    expect(s.fresh[token]).toMatchObject({ workspace: '/work', draft: 'Hello', pending: null, error: "Labmate couldn't start this chat." });
  });

  it('a fresh chat left with a draft is kept, and openFresh brings it back with the draft', async () => {
    const h = harness();
    await h.store.start();
    h.store.newChat('/work');
    const token = tokenOf(h.store.getState().open);
    h.store.setDraft('half typed');
    h.store.newChat('/other');
    expect(h.store.getState().fresh[token]).toMatchObject({ workspace: '/work', draft: 'half typed' });
    h.store.openFresh(token);
    expect(h.store.getState().open).toEqual({ kind: 'fresh', token });
    expect(h.store.getState().fresh[token].draft).toBe('half typed');
  });

  it('a fresh chat left empty is dropped', async () => {
    const h = harness();
    await h.store.start();
    h.store.newChat('/work');
    h.store.newChat('/other');
    expect(Object.values(h.store.getState().fresh).map((f) => f.workspace)).toEqual(['/other']);
  });

  it('newChat for a folder whose fresh chat is still empty opens that one, not another', async () => {
    const h = harness();
    await h.store.start();
    h.store.newChat('/work');
    const first = tokenOf(h.store.getState().open);
    h.store.newChat('/work');
    expect(tokenOf(h.store.getState().open)).toBe(first);
  });

  it('Started moves the fresh chat to its chat; the open chat follows only if it was the open one', async () => {
    const h = harness();
    await h.store.start();
    h.store.newChat('/work');
    const token = tokenOf(h.store.getState().open);
    void h.store.send('first');
    await settle();
    h.store.newChat('/other');
    h.sends[0].resolve({ conversation: 'c7', session: 's7', turn: 1 });
    await settle();
    const s = h.store.getState();
    expect(s.fresh[token]).toBeUndefined();
    expect(s.chats.c7).toMatchObject({ running: true, pending: 'first' });
    expect(s.open).toMatchObject({ kind: 'fresh' });
    expect(tokenOf(s.open)).not.toBe(token);
  });

  it('discardFresh removes a kept fresh chat, but not one with a send in flight', async () => {
    const h = harness();
    await h.store.start();
    h.store.newChat('/work');
    const token = tokenOf(h.store.getState().open);
    h.store.setDraft('scrap');
    h.store.newChat('/other');
    h.store.discardFresh(token);
    expect(h.store.getState().fresh[token]).toBeUndefined();
    h.store.newChat('/busy');
    const busy = tokenOf(h.store.getState().open);
    void h.store.send('in flight');
    await settle();
    h.store.newChat('/other');
    h.store.discardFresh(busy);
    expect(h.store.getState().fresh[busy]).toMatchObject({ pending: 'in flight' });
  });
});

describe('a chat the engine will not attach to', () => {
  it('a refused attach stops the running flag, drops the card, and reads the chat again', async () => {
    const id = 'c1';
    const h = harness({ running: [id], views: { c1: viewOf(id) }, refuseAttach: true });
    await h.store.start();
    await settle();
    const chat = h.store.getState().chats[id];
    expect(chat).toMatchObject({ running: false, approval: undefined, error: 'NotRunning' });
  });
});

describe('a chat that will not load', () => {
  it('a failed load keeps the chat, shows the error, and the next open tries again and applies what waited', async () => {
    const id = 'c1';
    const h = harness({ running: [], views: { c1: viewOf(id, [ev(id, turnStarted(), { seq: 1 })]) }, failOpens: 1 });
    await h.store.start();
    h.store.openChat(id);
    await settle();
    expect(h.store.getState().chats[id].error).toBe('The chat could not be read.');
    h.store.openChat(id);
    await settle();
    expect(h.store.getState().chats[id].turns).toHaveLength(1);
  });

  it('a send whose own load fails gives the text back to the draft, and does not reject', async () => {
    const id = 'c1';
    const h = harness({ running: [], views: { c1: viewOf(id) }, failOpens: 2 });
    await h.store.start();
    h.store.openChat(id);
    await settle();
    await expect(h.store.send('Hi')).resolves.toBeUndefined();
    expect(h.sends).toHaveLength(0);
    expect(h.store.getState().chats[id]).toMatchObject({ draft: 'Hi', running: false });
  });
});

describe('a start that fails', () => {
  it('shows the start error and can start again', async () => {
    const h = harness({ failFirstBoot: true });
    await h.store.start();
    expect(h.store.getState().startError).toBe('The engine is not answering.');
    await h.store.start();
    expect(h.store.getState().startError).toBeNull();
    expect(h.store.getState().bootstrap).not.toBeNull();
  });
});

describe('a queued message that cannot go', () => {
  it('gathers the rest of the queue into the draft, as any other ending does', async () => {
    const id = 'c1';
    const h = harness({ running: [], views: { c1: viewOf(id) } });
    await h.store.start();
    h.store.openChat(id);
    await settle();
    void h.store.send('start');
    await settle();
    h.store.queueText('one');
    h.store.queueText('two');
    // The run ends done: the first queued message goes, and the engine refuses it.
    h.sends[0].onEvents([ev(id, turnStarted('start')), ev(id, ended('done')), ev(id, { type: 'run_closed', saved: true })]);
    h.frames.run();
    await settle();
    expect(h.sends).toHaveLength(2);
    h.sends[1].reject(new Error('Labmate could not send that.'));
    await settle();
    expect(h.store.getState().chats[id]).toMatchObject({ queue: [], draft: 'one\n\ntwo', running: false, error: 'Labmate could not send that.' });
  });
});

describe('a deleted chat', () => {
  it('a late event for a deleted chat does not bring it back', async () => {
    const id = 'c1';
    const h = harness({ running: [id], views: { c1: viewOf(id) } });
    await h.store.start();
    await settle();
    const onEvents = h.attaches[0].onEvents;
    await h.store.remove(id);
    onEvents([ev(id, turnStarted(), { seq: null })]);
    h.frames.run();
    expect(h.store.getState().chats[id]).toBeUndefined();
  });
});

describe('settings', () => {
  it('a failed save is reported, and a newer change still goes out', async () => {
    const h = harness({ failFirstSave: true });
    await h.store.start();
    const first = h.store.saveSettings({ model: 'a' });
    const second = h.store.saveSettings({ model: 'b' });
    await Promise.all([first, second]);
    expect(h.calls.saved.map((x) => x.model)).toEqual(['a', 'b']);
    expect(h.store.getState().settingsError).toBeNull();
  });

  it('a failed save with nothing newer reports the error', async () => {
    const h = harness({ failFirstSave: true });
    await h.store.start();
    await h.store.saveSettings({ model: 'a' });
    expect(h.store.getState().settingsError).toBe('Settings could not be saved.');
  });
});

describe('a chat that could not be read', () => {
  it('reopening it reads it again from scratch, with no doubled turns', async () => {
    const id = 'c1';
    const stored = [ev(id, turnStarted(), { seq: 1 })];
    const h = harness({ running: [], views: { c1: viewOf(id, stored) } });
    await h.store.start();
    h.store.openChat(id);
    await settle();
    h.store.openChat(id);
    await settle();
    expect(h.store.getState().chats[id].turns).toHaveLength(1);
  });
});

describe('a chat the view cannot continue', () => {
  it('keeps the reason the view gave, so the chat can say why it is blocked', async () => {
    const id = 'c1';
    const h = harness({ running: [], views: { c1: { ...viewOf(id), blocked_reason: 'The model is not set up.' } } });
    await h.store.start();
    h.store.openChat(id);
    await settle();
    expect(h.store.getState().chats[id].blockedReason).toBe('The model is not set up.');
  });
});

describe('a queued message going out', () => {
  it('leaves the draft the user is typing alone', async () => {
    const id = 'c1';
    const h = harness({ running: [], views: { c1: viewOf(id) } });
    await h.store.start();
    h.store.openChat(id);
    await settle();
    void h.store.send('start');
    await settle();
    h.store.queueText('one');
    h.store.setDraft('typed');
    h.sends[0].onEvents([ev(id, turnStarted('start')), ev(id, ended('done')), ev(id, { type: 'run_closed', saved: true })]);
    h.frames.run();
    await settle();
    expect(h.sends).toHaveLength(2);
    expect(h.store.getState().chats[id].draft).toBe('typed');
  });
});
