// Picks the engine the view talks to. Inside Tauri it is the real one, unless the app was started
// with a replay (`LABMATE_REPLAY`, which the engine reports in Bootstrap). In a plain browser it is
// the replay, from the page's `replay` parameter.
import { createReplayApi, replaySpecFromUrl } from './replay';
import { createTauriApi } from './tauri';
import type { Api } from './types';

export const isTauri = (): boolean => typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

export async function selectApi(): Promise<Api> {
  if (!isTauri()) {
    return createReplayApi({ spec: replaySpecFromUrl(window.location.search), mac: /Mac/.test(navigator.userAgent) });
  }
  const real = createTauriApi();
  const boot = await real.bootstrap();
  return boot.replay ? createReplayApi({ spec: boot.replay, mac: boot.mac }) : real;
}
