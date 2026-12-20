// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';

// The meter loads only when the replay asks for it: a normal launch, and a replay without
// `meter=1`, must not load the meter module at all.
const state = vi.hoisted(() => ({ replay: null as string | null, started: [] as unknown[] }));

vi.mock('./tauri', () => ({
  createTauriApi: () => ({
    bootstrap: async () => ({ replay: state.replay, mac: true }),
    recordMeter: async () => {},
  }),
}));

vi.mock('../measure/frameMeter', () => ({
  startFrameMeter: (target: unknown) => {
    state.started.push(target);
  },
}));

beforeEach(() => {
  state.started.length = 0;
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

describe('the speed meter in a Tauri window', () => {
  it('starts the meter for a replay with meter=1, recording through the engine', async () => {
    state.replay = 'stream&rate=100&history=30&meter=1';
    const { selectApi } = await import('./select');
    await selectApi();
    await vi.waitFor(() => expect(state.started.length).toBe(1));
    expect(state.started[0]).toMatchObject({ fixture: 'stream', run: 'stream&rate=100&history=30&meter=1' });
    expect(typeof (state.started[0] as { record: unknown }).record).toBe('function');
  });

  it('does not start the meter for a replay without meter=1', async () => {
    state.replay = 'stream&rate=100&history=30';
    const { selectApi } = await import('./select');
    await selectApi();
    await new Promise((r) => setTimeout(r, 20));
    expect(state.started).toEqual([]);
  });
});
