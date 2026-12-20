// The sentences the window says, in one place, so the wording is decided once.

/** A turn the store could not write: the conversation may have moved on, or nothing was kept. */
export const UNSAVED_TURN =
  "This turn wasn't saved to the conversation. It may have been continued somewhere else, or the store couldn't be written.";

/** A turn the engine lists as unsaved when the chat is read: cut off, lost a race, or still running elsewhere. */
export const NOT_IN_CHAT = "This turn isn't saved in the chat, so the model won't remember it.";

/** The config trouble in one sentence, with the folder or file it is about (the box's banner). */
export function configSentence(config: { state: 'missing'; path: string } | { state: 'invalid'; path: string; message: string }): string {
  return config.state === 'missing'
    ? `Labmate's config folder ${config.path} has no harness.toml.`
    : `${config.message} The file is in ${config.path}.`;
}

export const missingFolder = (path: string): string =>
  `The folder ${path} no longer exists, so this chat can be read but not continued.`;

export const deleteQuestion = (title: string): string => `Delete "${title}"? Its messages and trace are removed for good.`;

/** Shown beside a chat's delete while a run or a send is in flight. */
export const STOP_FIRST = 'Stop it first';

export const NEW_CHAT_IN_FOLDER = 'New chat in this folder';

export const CANNOT_DRAW = "This chat couldn't be drawn";
