// What the loading and sending halves of the store share: the state, its listeners, and the
// per-chat bookkeeping that says what has been read and what has been removed.
import type { Api, OnEvents } from '../api/types';
import type { UiEnvelope } from '../bindings/UiEnvelope';
import type { StoreState, FreshOpen } from './model';
import type { Chat } from './types';

/** An event on its way in: `token` names the fresh chat whose send it came from, if any. */
export interface Item {
  envelope: UiEnvelope;
  token: number | null;
}

export interface Meta {
  /** The stored events are applied; live events apply directly. */
  loaded: boolean;
  loading: Promise<void> | null;
  /** Live events held until the stored ones are in. Null when nothing is waiting. */
  buffer: Item[] | null;
  /** The highest stored seq applied, per session. */
  seen: Map<string, number>;
}

export interface Core {
  api: Api;
  /** The text and workspace of each fresh chat's send, by token, for a chat that may not be open. */
  fresh: Map<number, { workspace: string; text: string }>;
  state(): StoreState;
  set(next: StoreState): void;
  patchChat(id: string, change: (c: Chat) => Chat): void;
  setFresh(token: number, change: (f: FreshOpen) => FreshOpen): void;
  metaOf(id: string): Meta;
  isGone(id: string): boolean;
  forget(id: string): void;
  push(item: Item): void;
  onEvents(token: number | null): OnEvents;
  newToken(): number;
  refreshList(): Promise<void>;
}

export function newMeta(): Meta {
  return { loaded: false, loading: null, buffer: null, seen: new Map() };
}
