// The open chat's folder, for the view. A primitive, so the view re-renders only when it changes.
import { useSelected } from '../state/hooks';
import { openFolder } from './openFolder';

export function useOpenFolder(): string | undefined {
  return useSelected(openFolder);
}
