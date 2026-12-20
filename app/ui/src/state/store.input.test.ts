// What the input box needs from the store: the store's draft is the only draft, a send names its
// chat, a fresh chat can change folder, an answer names the question it was shown, errors can be
// dismissed and say whether a retry makes sense, and Stop never rejects.
import { describe, expect, it } from 'vitest';
import type { UiEvent } from '../bindings/UiEvent';
import { ev, harness, settle, turnStarted, viewOf } from './storeHarness';

const asked = (id: string, command = 'rm -rf build'): UiEvent => ({ type: 'approval_asked', call_id: id, tool: 'shell', command, folder: '/w', covers: null });

describe('send names its chat', () => {
  it('sends to the chat that was open when Send was pressed, not the one open now', async () => {
    const h = harness({ listed: ['c1', 'c2'], views: { c1: viewOf('c1'), c2: viewOf('c2') } });
    await h.store.start();
    h.store.openChat('c1');
    await settle();
    const target = h.store.getState().open;
    h.store.openChat('c2');
    await settle();
    void h.store.send('for c1', target);
    await settle();
    expect(h.sends).toHaveLength(1);
    expect(h.sends[0].args).toMatchObject({ conversation: 'c1', goal: 'for c1' });
  });

  it('a fresh chat that has become a real chat is followed to it, and its text is sent there', async () => {
    const h = harness();
    await h.store.start();
    h.store.newChat('/work');
    const fresh = h.store.getState().open;
    const first = h.store.send('first');
    h.sends[0].resolve({ conversation: 'c7', session: 's7', turn: 1 });
    await first;
    h.store.newChat('/other');
    await h.store.send('second', fresh);
    await settle();
    // The chat is running, so the text waits in its queue: sent to c7, kept, and not sent twice.
    expect(h.sends).toHaveLength(1);
    expect(h.store.getState().chats.c7.queue.map((q) => q.text)).toEqual(['second']);
  });

  it('a fresh chat that is gone keeps the text in a new chat instead of dropping it', async () => {
    const h = harness();
    await h.store.start();
    h.store.newChat('/work');
    const fresh = h.store.getState().open;
    if (fresh.kind !== 'fresh') throw new Error('expected a fresh chat');
    h.store.discardFresh(fresh.token);
    await h.store.send('kept', fresh);
    expect(h.sends).toHaveLength(0);
    expect(JSON.stringify(h.store.getState().fresh)).toContain('kept');
  });

  it('typed on during the model check: only what was sent leaves the box', async () => {
    const h = harness();
    await h.store.start();
    // Send was pressed with 'go'; the model check takes a while, and the box goes on writing the draft.
    h.store.setDraft('go');
    h.store.setDraft('go and more');
    const sending = h.store.send('go');
    await settle();
    expect(Object.values(h.store.getState().fresh)[0].draft).toBe('and more');
    h.sends[0].resolve({ conversation: 'c7', session: 's7', turn: 1 });
    await sending;
  });

  it.each([
    ['a space the user has just typed stays', 'go and ', 'and '],
    ['a line break the user has just typed stays', 'go\n\n- one\n', '- one\n'],
    ['the first line typed after it keeps its indentation', 'go\n    indented', '    indented'],
    ['a longer word that begins with it is not cut', 'good morning', 'good morning'],
  ])('%s', async (_, draft, left) => {
    const h = harness();
    await h.store.start();
    h.store.setDraft(draft);
    void h.store.send('go');
    await settle();
    expect(Object.values(h.store.getState().fresh)[0].draft).toBe(left);
  });

  it('text that came back above the draft, and text typed below it, both stay when the middle is sent', async () => {
    const h = harness({ listed: ['c1'], views: { c1: viewOf('c1') } });
    await h.store.start();
    h.store.openChat('c1');
    await settle();
    h.store.setDraft('came back\n\nsent text and typed after');
    void h.store.send('sent text');
    await settle();
    expect(h.store.getState().chats.c1.draft).toBe('came back\n\nand typed after');
  });

  it('a chat deleted during the check keeps the text in a new chat, as a fresh chat that is gone does', async () => {
    const h = harness({ listed: ['c1'], views: { c1: viewOf('c1') } });
    await h.store.start();
    h.store.openChat('c1');
    await settle();
    const to = h.store.getState().open;
    await h.store.remove('c1');
    await h.store.send('kept', to);
    expect(h.sends).toHaveLength(0);
    expect(JSON.stringify(h.store.getState().fresh)).toContain('kept');
  });

  it('text typed after Send was pressed stays in the draft', async () => {
    const h = harness();
    await h.store.start();
    h.store.setDraft('go');
    const sending = h.store.send('go');
    h.store.setDraft('go and more');
    await settle();
    expect(Object.values(h.store.getState().fresh)[0].draft).toBe('go and more');
    h.sends[0].resolve({ conversation: 'c7', session: 's7', turn: 1 });
    await sending;
  });
});

describe('a fresh chat changes its folder', () => {
  it('in place, keeping its draft, and the folder becomes the default for new chats', async () => {
    const h = harness({ settings: { workspace: '/home' } });
    await h.store.start();
    h.store.setDraft('typed');
    const before = h.store.getState().open;
    h.store.setWorkspace('/other');
    await settle();
    const s = h.store.getState();
    expect(s.open).toEqual(before);
    expect(Object.values(s.fresh)).toEqual([expect.objectContaining({ workspace: '/other', draft: 'typed' })]);
    expect(h.calls.saved.at(-1)).toMatchObject({ workspace: '/other' });
  });

  it('a new chat made while the folder is still being saved gets that folder', async () => {
    const h = harness({ settings: { workspace: '/home' }, slowSave: true });
    await h.store.start();
    h.store.setWorkspace('/other');
    h.store.setDraft('keep');
    h.store.newChat();
    expect(Object.values(h.store.getState().fresh).map((f) => f.workspace)).toContain('/other');
    expect(h.store.getState().fresh[(h.store.getState().open as { token: number }).token].workspace).toBe('/other');
  });

  it('does nothing once a message has been sent', async () => {
    const h = harness({ settings: { workspace: '/home' } });
    await h.store.start();
    void h.store.send('go');
    h.store.setWorkspace('/other');
    await settle();
    expect(Object.values(h.store.getState().fresh)[0].workspace).toBe('/home');
    expect(h.calls.saved).toEqual([]);
  });

  it('does nothing on a chat', async () => {
    const h = harness({ listed: ['c1'], views: { c1: viewOf('c1') } });
    await h.store.start();
    h.store.openChat('c1');
    await settle();
    h.store.setWorkspace('/other');
    expect(h.calls.saved).toEqual([]);
  });
});

describe('answering names the question that was shown', () => {
  const withQuestion = async () => {
    const h = harness({ running: ['c1'], views: { c1: viewOf('c1') } });
    await h.store.start();
    await settle();
    h.attaches[0].onEvents([ev('c1', asked('a1'), { seq: 1 })]);
    h.frames.run();
    return h;
  };

  it('is taken for the question in the chat, once', async () => {
    const h = await withQuestion();
    const card = h.store.getState().chats.c1.approval!;
    const first = h.store.answer(card, 'allow_once');
    const second = h.store.answer(card, 'allow_once');
    expect(await first).toBe(true);
    expect(await second).toBe(false);
    expect(h.calls.answers).toHaveLength(1);
  });

  it('is refused for an earlier question once the next one, with the same id and command, is shown', async () => {
    const h = await withQuestion();
    const old = h.store.getState().chats.c1.approval!;
    h.attaches[0].onEvents([ev('c1', { type: 'approval_answered', call_id: 'a1', answer: 'allow_once', waited_ms: 1 }, { seq: 2 }), ev('c1', asked('a1'), { seq: 3 })]);
    h.frames.run();
    const next = h.store.getState().chats.c1.approval!;
    expect(next).toEqual(old);
    expect(next).not.toBe(old);
    expect(await h.store.answer(old, 'allow_once')).toBe(false);
    expect(h.calls.answers).toEqual([]);
  });

  it('is refused for a question shown before a reload, even though the reload shows the same question', async () => {
    const h = harness({ running: ['c1'], views: { c1: viewOf('c1', [ev('c1', turnStarted(), { session: 's1', seq: 1 }), ev('c1', { type: 'incomplete' }, { session: 's1' })]) } });
    await h.store.start();
    await settle();
    h.attaches[0].onEvents([ev('c1', asked('a1'), { seq: 2 })]);
    h.frames.run();
    const old = h.store.getState().chats.c1.approval!;
    h.store.openChat('c1');
    await settle();
    h.attaches[1].onEvents([ev('c1', asked('a1'), { seq: 2 })]);
    h.frames.run();
    const next = h.store.getState().chats.c1.approval!;
    expect(next).toEqual(old);
    expect(await h.store.answer(old, 'allow_once')).toBe(false);
  });

  it('is refused for a question when another chat is open', async () => {
    const h = await withQuestion();
    const card = h.store.getState().chats.c1.approval!;
    h.store.newChat('/work');
    expect(await h.store.answer(card, 'allow_once')).toBe(false);
  });

  it('a failed answer says so on the chat and resolves false, and a retry makes no sense', async () => {
    const h = harness({ running: ['c1'], views: { c1: viewOf('c1') }, failAnswer: true });
    await h.store.start();
    await settle();
    h.attaches[0].onEvents([ev('c1', asked('a1'), { seq: 1 })]);
    h.frames.run();
    expect(await h.store.answer(h.store.getState().chats.c1.approval!, 'allow_once')).toBe(false);
    expect(h.store.getState().chats.c1).toMatchObject({ error: 'The question was already over.', retry: false });
  });
});

describe('errors', () => {
  it('can be dismissed, and the same error can show again later', async () => {
    const h = harness();
    await h.store.start();
    h.store.newChat('/work');
    const first = h.store.send('x');
    h.sends[0].reject(new Error('The engine said no.'));
    await first;
    expect(Object.values(h.store.getState().fresh)[0].error).toMatch(/engine said no/);
    h.store.dismissError();
    expect(Object.values(h.store.getState().fresh)[0]).toMatchObject({ error: null, retry: false });
    const second = h.store.send('x');
    h.sends[1].reject(new Error('The engine said no.'));
    await second;
    expect(Object.values(h.store.getState().fresh)[0].error).toMatch(/engine said no/);
  });

  it('a failed send says a retry makes sense, with its text back in the draft', async () => {
    const h = harness({ listed: ['c1'], views: { c1: viewOf('c1') } });
    await h.store.start();
    h.store.openChat('c1');
    await settle();
    const sending = h.store.send('again');
    await settle();
    h.sends[0].reject(new Error('No luck.'));
    await sending;
    expect(h.store.getState().chats.c1).toMatchObject({ error: 'No luck.', retry: true, draft: 'again' });
    h.store.dismissError();
    expect(h.store.getState().chats.c1).toMatchObject({ error: null, retry: false });
  });

  it('a failed start says a retry makes sense on the fresh chat', async () => {
    const h = harness();
    await h.store.start();
    const sending = h.store.send('go');
    h.sends[0].reject(new Error('No luck.'));
    await sending;
    expect(Object.values(h.store.getState().fresh)[0]).toMatchObject({ retry: true, draft: 'go' });
  });

  it('a failed load, delete or stop is not a retry', async () => {
    const h = harness({ listed: ['c1'], failOpens: 1, failDeletes: 1 });
    await h.store.start();
    h.store.openChat('c1');
    await settle();
    expect(h.store.getState().chats.c1).toMatchObject({ retry: false });
    expect(h.store.getState().chats.c1.error).not.toBeNull();
    await expect(h.store.remove('c1')).rejects.toThrow();
    expect(h.store.getState().chats.c1).toMatchObject({ retry: false });
  });

  it('a send that works clears the retry', async () => {
    const h = harness();
    await h.store.start();
    const first = h.store.send('go');
    h.sends[0].reject(new Error('No luck.'));
    await first;
    const second = h.store.send('go');
    expect(Object.values(h.store.getState().fresh)[0]).toMatchObject({ error: null, retry: false });
    h.sends[1].resolve({ conversation: 'c7', session: 's7', turn: 1 });
    await second;
  });
});

describe('stop', () => {
  it('never rejects: a failure goes to the chat error, with no retry', async () => {
    const h = harness({ listed: ['c1'], views: { c1: viewOf('c1') }, failStop: true });
    await h.store.start();
    h.store.openChat('c1');
    await settle();
    await expect(h.store.stop()).resolves.toBeUndefined();
    expect(h.store.getState().chats.c1).toMatchObject({ error: 'The run could not be stopped.', retry: false });
  });
});

describe('reloading the config', () => {
  it('reads the bootstrap again and changes nothing else', async () => {
    const h = harness({ running: [], listed: ['c1'], views: { c1: viewOf('c1') } });
    await h.store.start();
    h.store.openChat('c1');
    await settle();
    const before = h.store.getState();
    const boots = h.calls.boots;
    await h.store.reloadConfig();
    const after = h.store.getState();
    expect(h.calls.boots).toBe(boots + 1);
    expect(after.open).toEqual(before.open);
    expect(after.list).toBe(before.list);
    expect(after.chats).toBe(before.chats);
    expect(after.fresh).toBe(before.fresh);
  });
});
