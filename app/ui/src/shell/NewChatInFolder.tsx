// The button a chat that cannot be continued offers: a new chat in the same folder. The input box
// shows it beside a missing folder or a blocked chat's reason.
import { useStore } from '../state/context';
import { NEW_CHAT_IN_FOLDER } from './notices';

export function NewChatInFolder({ folder }: { folder: string }) {
  const store = useStore();
  return (
    <button type="button" className="secondary-button" onClick={() => store.newChat(folder)}>
      {NEW_CHAT_IN_FOLDER}
    </button>
  );
}
