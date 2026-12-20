// Picks the engine the view talks to. Inside Tauri it is the real one, unless the app was started
// with a replay (`LABMATE_REPLAY`, which the engine reports in Bootstrap). In a plain browser it is
// the replay, from the page's `replay` parameter. The replay is loaded only when it is used.
import { meterRequested } from './replayData';
import { createTauriApi } from './tauri';
import type { Api } from './types';

export const isTauri = (): boolean => typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

export async function selectApi(): Promise<Api> {
  if (!isTauri()) {
    const { createReplayApi, replaySpecFromUrl } = await import('./replay');
    return createReplayApi({ spec: replaySpecFromUrl(window.location.search), mac: /Mac/.test(navigator.userAgent) });
  }
  const real = createTauriApi();
  let replay: string | null = null;
  let mac = false;
  try {
    const boot = await real.bootstrap();
    replay = boot.replay;
    mac = boot.mac;
  } catch {
    // The window still opens: the store reports the failure to start, and offers to try again.
    return real;
  }
  if (!replay) return real;
  const { createReplayApi } = await import('./replay');
  const api = createReplayApi({ spec: replay, mac, record: real.recordMeter });
  // The meter loads only for a replay that asks for it, so a normal launch never loads it.
  if (meterRequested(replay)) {
    const { startFrameMeter } = await import('../measure/frameMeter');
    startFrameMeter({ fixture: replay.split('&')[0], run: replay, record: api.recordMeter });
  }
  return api;
}
