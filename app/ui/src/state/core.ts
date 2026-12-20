// What the loading and sending halves of the store share: the state, its listeners, and the
// per-chat bookkeeping that says what has been read and what has been removed.
import type { Api, OnEvents } from '../api/types';
import type { UiEnvelope } from '../bindings/UiEnvelope';
import type { StoreState, FreshChat } from './model';
import type { Chat } from './types';

/** An event on its way in: `token` names the fresh chat whose send it came from, if any. */
export interface Item {
  envelope: UiEnvelope;
  token: number | null;
  /** The attach this came from. An item from an attach that was since dropped is not applied. */
  attach?: number;
}

export interface Meta {
  /** The stored events are applied; live events apply directly. */
  loaded: boolean;
  loading: Promise<void> | null;
  /** Live events held until the stored ones are in. Null when nothing is waiting. */
  buffer: Item[] | null;
  /** The highest stored seq applied, per session. */
  seen: Map<string, number>;
  /** This chat is read again while its run's events come over the channel of the send, which has no catch-up of its own. */
  ownRun: boolean;
  /**
   * Set once the stored events are in, for an own run: streamed text that comes next may be older
   * than them, so it is dropped until the next model call, as the engine's own catch-up does.
   */
  streamHold: boolean;
}

export interface Core {
  api: Api;
  state(): StoreState;
  set(next: StoreState): void;
  patchChat(id: string, change: (c: Chat) => Chat): void;
  patchFresh(token: number, change: (f: FreshChat) => FreshChat): void;
  metaOf(id: string): Meta;
  isGone(id: string): boolean;
  forget(id: string): void;
  push(item: Item): void;
  onEvents(token: number | null): OnEvents;
  refreshList(): Promise<void>;
  /** The chat each fresh chat became, by token. */
  adopted: Map<number, string>;
}

export function newMeta(): Meta {
  return { loaded: false, loading: null, buffer: null, seen: new Map(), ownRun: false, streamHold: false };
}
