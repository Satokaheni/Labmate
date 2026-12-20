// What a message runs with is fixed when Send is pressed: later changes, in any chat, don't reach
// a message already sent, queued, waiting for a read, or waiting for a chat to start.
import { describe, expect, it } from 'vitest';
import type { ModelInfo } from '../bindings/ModelInfo';
import { ended, ev, harness, settle, turnStarted, viewOf } from './storeHarness';

const model = (name: string, can_set_budget: boolean): ModelInfo => ({ name, provider: 'openai', context_window: 1000, turn_budget: 10, can_set_budget });
const MODELS = [model('m1', true), model('m2', false)];

describe('a message keeps what it was sent with', () => {
  it('a queued message goes out with the mode it was queued with, whatever was chosen since, in any chat', async () => {
    const h = harness({ views: { A: viewOf('A'), B: viewOf('B') }, models: MODELS, settings: { model: 'm1', mode: 'workspace-write', turn_budget: 20 } });
    await h.store.start();
    h.store.openChat('A');
    await settle();
    void h.store.send('first');
    await settle();
    h.store.queueText('delete the old build folder');
    h.store.openChat('B');
    await settle();
    await h.store.saveSettings({ mode: 'full-access', model: 'm2', turn_budget: 99 });
    h.sends[0].onEvents([ev('A', turnStarted('first')), ev('A', ended('done')), ev('A', { type: 'run_closed', saved: true })]);
    h.frames.run();
    await settle();
    expect(h.sends).toHaveLength(2);
    expect(h.sends[1].args).toMatchObject({ goal: 'delete the old build folder', mode: 'workspace-write', model: 'm1', turn_budget: 20 });
  });

  it('a send keeps what it was given, even when the settings change before the store sends it', async () => {
    const h = harness({ views: { A: viewOf('A') }, models: MODELS, settings: { model: 'm1', mode: 'read-only' } });
    await h.store.start();
    h.store.openChat('A');
    await settle();
    const run = { model: 'm1', turn_budget: null, mode: 'read-only' as const };
    await h.store.saveSettings({ mode: 'full-access' });
    void h.store.send('hello', undefined, run);
    await settle();
    expect(h.sends[0].args.mode).toBe('read-only');
  });

  it('a second message to a chat that is starting waits with its own settings', async () => {
    const h = harness({ models: MODELS, settings: { model: 'm1', mode: 'read-only' } });
    await h.store.start();
    h.store.newChat('/work');
    void h.store.send('first');
    await settle();
    await h.store.saveSettings({ mode: 'full-access' });
    void h.store.send('second');
    await h.store.saveSettings({ mode: 'workspace-write' });
    await settle();
    h.sends[0].resolve({ conversation: 'c7', session: 's7', turn: 1 });
    await settle();
    h.sends[0].onEvents([ev('c7', turnStarted('first'), { session: 's7' }), ev('c7', ended('done'), { session: 's7' }), ev('c7', { type: 'run_closed', saved: true }, { session: 's7' })]);
    h.frames.run();
    await settle();
    expect(h.sends[0].args.mode).toBe('read-only');
    expect(h.sends[1].args).toMatchObject({ goal: 'second', mode: 'full-access' });
  });

  it('a send that waits for its chat to be read keeps its settings', async () => {
    const h = harness({ views: { A: viewOf('A') }, manualOpen: true, models: MODELS, settings: { model: 'm1', mode: 'read-only' } });
    await h.store.start();
    h.store.openChat('A');
    void h.store.send('hello');
    await h.store.saveSettings({ mode: 'full-access' });
    h.opens[0].resolve(viewOf('A'));
    await settle();
    expect(h.sends[0].args.mode).toBe('read-only');
  });

  it('text that comes back into the box drops its settings: the next send reads the pill again', async () => {
    const h = harness({ views: { A: viewOf('A') }, models: MODELS, settings: { model: 'm1', mode: 'read-only' } });
    await h.store.start();
    h.store.openChat('A');
    await settle();
    void h.store.send('first');
    await settle();
    h.store.queueText('later');
    await h.store.saveSettings({ mode: 'full-access' });
    h.sends[0].onEvents([ev('A', turnStarted('first')), ev('A', ended('cancelled')), ev('A', { type: 'run_closed', saved: true })]);
    h.frames.run();
    await settle();
    expect(h.store.getState().chats.A.draft).toBe('later');
    expect(h.store.getState().chats.A.queue).toEqual([]);
    void h.store.send('later');
    await settle();
    expect(h.sends[1].args.mode).toBe('full-access');
  });
});
