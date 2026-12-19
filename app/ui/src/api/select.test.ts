// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest';
import type { Api } from './types';

const fake = vi.hoisted(() => ({ bootstrap: () => Promise.reject(new Error('The engine is not answering.')) }));
vi.mock('./tauri', () => ({ createTauriApi: () => fake }));

describe('the engine in a Tauri window', () => {
  it('when the engine does not answer at the start, the real engine is still used, so the store can report it', async () => {
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    const { selectApi } = await import('./select');
    expect(await selectApi()).toBe(fake as unknown as Api);
  });
});
