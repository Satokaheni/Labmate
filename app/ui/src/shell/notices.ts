// The sentences the window says, in one place, so the wording is decided once.

/** A turn the store could not write: the conversation may have moved on, or nothing was kept. */
export const UNSAVED_TURN =
  "This turn wasn't saved to the conversation. It may have been continued somewhere else, or the store couldn't be written.";

/** A turn with no end that the store did not keep. */
export const CUT_OFF_TURN = "This turn was cut off before it was saved, so the model won't remember it.";

export const missingFolder = (path: string): string =>
  `The folder ${path} no longer exists, so this chat can be read but not continued.`;

export const deleteQuestion = (title: string): string => `Delete "${title}"? Its messages and trace are removed for good.`;

/** Shown beside a chat's delete while a run or a send is in flight. */
export const STOP_FIRST = 'Stop it first';

export const NEW_CHAT_IN_FOLDER = 'New chat in this folder';

export const CANNOT_DRAW = "This chat couldn't be drawn";
