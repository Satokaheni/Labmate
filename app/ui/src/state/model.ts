// The shapes the store holds and the view reads. `OpenChat` is what is on screen: a chat, or a
// fresh chat not yet started.
import type { AnswerChoice } from '../bindings/AnswerChoice';
import type { Bootstrap } from '../bindings/Bootstrap';
import type { ConversationInfo } from '../bindings/ConversationInfo';
import type { Settings } from '../bindings/Settings';
import type { Chat } from './types';

export type FreshOpen = { kind: 'fresh'; token: number; workspace: string; draft: string; pending: string | null; error: string | null };
export type OpenChat = { kind: 'chat'; id: string } | FreshOpen;

export interface StoreState {
  bootstrap: Bootstrap | null;
  list: ConversationInfo[];
  chats: Record<string, Chat>;
  open: OpenChat;
  /** Why the store could not start (the engine could not be read); the view shows it and can retry. */
  startError: string | null;
  /** The last settings save that failed. */
  settingsError: string | null;
}

export interface Store {
  getState(): StoreState;
  subscribe(listener: () => void): () => void;
  /** Starts (or, after a failed start, tries again). Never rejects: a failure is in `startError`. */
  start(): Promise<void>;
  openChat(id: string): void;
  newChat(workspace?: string): void;
  send(text: string): Promise<void>;
  stop(): Promise<void>;
  answer(callId: string, answer: AnswerChoice): Promise<void>;
  setDraft(text: string): void;
  queueText(text: string): void;
  removeQueued(index: number): void;
  rename(id: string, title: string): Promise<void>;
  remove(id: string): Promise<void>;
  refreshList(): Promise<void>;
  saveSettings(patch: Partial<Settings>): Promise<void>;
}

export interface StoreOptions {
  /** Runs `cb` on the next frame. Tests pass a hand-run scheduler. */
  schedule?: (cb: () => void) => void;
}
