// The line under a turn's end when the model has no memory of that turn. A run that closed unsaved
// names both causes; a turn the engine lists as unsaved when the chat is read says only what is sure.
import { NOT_IN_CHAT, UNSAVED_TURN } from '../shell/notices';

export function UnsavedTurn({ listed = false }: { listed?: boolean }) {
  return (
    <p role="note" className="unsaved-turn">
      {listed ? NOT_IN_CHAT : UNSAVED_TURN}
    </p>
  );
}
