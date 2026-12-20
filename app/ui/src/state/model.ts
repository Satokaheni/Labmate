// The shapes the store holds and the view reads. `OpenChat` is what is on screen: a chat, or a
// fresh chat not yet started.
import type { AnswerChoice } from '../bindings/AnswerChoice';
import type { Bootstrap } from '../bindings/Bootstrap';
import type { ConversationInfo } from '../bindings/ConversationInfo';
import type { Settings } from '../bindings/Settings';
import type { Approval, Chat, Queued, RunSettings } from './types';

/** A fresh chat not yet started. It is kept while it has a draft, a send in flight, or an error. */
export interface FreshChat {
  token: number;
  workspace: string;
  draft: string;
  pending: string | null;
  error: string | null;
  /** True only when the start failed and its text is back in the draft. */
  retry: boolean;
  /** Sends that came while the chat was starting, in order. They move to the chat when it starts. */
  queue: Queued[];
}

/** What is on screen: a chat, or a fresh chat (by its token). */
export type OpenChat = { kind: 'chat'; id: string } | { kind: 'fresh'; token: number };

export interface StoreState {
  bootstrap: Bootstrap | null;
  list: ConversationInfo[];
  chats: Record<string, Chat>;
  open: OpenChat;
  /** Fresh chats kept by token: the open one, and any the user left with something in them. */
  fresh: Record<number, FreshChat>;
  /** Why the store could not start (the engine could not be read); the view shows it and can retry. */
  startError: string | null;
  /** The last settings save that failed. */
  settingsError: string | null;
  /** The last folder dialog that failed. One place for it, whichever screen asked. */
  folderError: string | null;
}

export interface Store {
  getState(): StoreState;
  subscribe(listener: () => void): () => void;
  /** Starts (or, after a failed start, tries again). Never rejects: a failure is in `startError`. */
  start(): Promise<void>;
  openChat(id: string): void;
  newChat(workspace?: string): void;
  /** Opens a kept fresh chat. */
  openFresh(token: number): void;
  /** Drops a kept fresh chat. A chat with a send in flight is not dropped. */
  discardFresh(token: number): void;
  /** Sends `text` to `to`, or to the open chat. A fresh chat that has become a chat is followed to it. */
  send(text: string, to?: OpenChat, run?: RunSettings): Promise<void>;
  /** Never rejects: a failure goes to the open chat's error. */
  stop(): Promise<void>;
  /**
   * Answers the question as it was shown: only the very object now in the open chat's `approval` is
   * taken, and once. Resolves to false when the answer was not taken.
   */
  answer(question: Approval, choice: AnswerChoice): Promise<boolean>;
  /** The open fresh chat changes its folder in place; nothing once a message was sent. The folder becomes the default. */
  setWorkspace(folder: string): void;
  /** Opens the folder dialog; the folder goes to the open fresh chat. A failure is in `folderError`. Never rejects. */
  chooseFolder(): Promise<void>;
  dismissFolderError(): void;
  /** A send that could not go (the model did not answer): the error, with Retry, on the chat it was sent from. */
  failSend(to: OpenChat, message: string): void;
  /** Clears the open chat's error. */
  dismissError(): void;
  setDraft(text: string): void;
  /** `run` is what the message was sent with; without it, what the settings say now. */
  queueText(text: string, run?: RunSettings): void;
  removeQueued(index: number): void;
  rename(id: string, title: string): Promise<void>;
  remove(id: string): Promise<void>;
  refreshList(): Promise<void>;
  saveSettings(patch: Partial<Settings>): Promise<void>;
  /** Reads the config again (the engine's bootstrap), and changes nothing else. Rejects when the read fails. */
  reloadConfig(): Promise<void>;
}

export interface StoreOptions {
  /** Runs `cb` on the next frame. Tests pass a hand-run scheduler. */
  schedule?: (cb: () => void) => void;
}
