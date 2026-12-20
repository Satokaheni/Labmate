// The line under a turn's end when the store could not keep that turn. The chat column shows it when
// the turn's `saved` is false.
import { UNSAVED_TURN } from './notices';

export function UnsavedTurn() {
  return (
    <p role="note" className="unsaved-turn">
      {UNSAVED_TURN}
    </p>
  );
}
