// The line under a turn's end when the model has no memory of that turn: the store could not keep
// it, or it was cut off before it was written. Both the live chat and a reopened one show it.
import { CUT_OFF_TURN, UNSAVED_TURN } from '../shell/notices';

export function UnsavedTurn({ cutOff = false }: { cutOff?: boolean }) {
  return (
    <p role="note" className="unsaved-turn">
      {cutOff ? CUT_OFF_TURN : UNSAVED_TURN}
    </p>
  );
}
