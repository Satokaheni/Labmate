// Where the input box goes. The box itself comes with the composer; until it is merged this is a plain
// placeholder, in the same place under the chat and in the middle of an empty chat.
export function ComposerSlot() {
  return (
    <div className="composer-slot" data-slot="composer">
      Message box goes here
    </div>
  );
}
