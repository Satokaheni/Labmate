// Which notice the box shows, when several things have gone wrong at once. A pure function: the
// order below is the order of what matters most to the message the user is about to send. The box
// turns the result's `retry`, `close` and `action` into calls.

export interface BannerInputs {
  /** The model check's failure, for this chat. */
  notice: string | null;
  /** The store's error for this chat, and whether sending again makes sense. */
  storeError: string | null;
  storeRetry: boolean;
  settingsError: string | null;
  folderError: string | null;
  configError: string | null;
  /** Why this chat can't be continued. */
  blocked: string | null;
  /** The engine blocked the chat (not a missing folder), and the folder is still there. */
  canStartInFolder: boolean;
  /** The sentence for a config that is missing or invalid, once the start is done. */
  setupMessage: string | null;
}

export type BannerClose = 'notice' | 'store' | 'settings' | 'folder' | 'config';

export interface BannerChoice {
  message: string;
  /** What Retry does, if there is a Retry. */
  retry?: 'send' | 'config';
  retryLabel?: string;
  close?: BannerClose;
  action?: 'new-chat-in-folder';
}

export function chooseBanner(i: BannerInputs): BannerChoice | null {
  if (i.notice !== null) return { message: i.notice, retry: 'send', close: 'notice' };
  if (i.storeError !== null) return { message: i.storeError, retry: i.storeRetry ? 'send' : undefined, close: 'store' };
  if (i.settingsError !== null) return { message: i.settingsError, close: 'settings' };
  if (i.folderError !== null) return { message: i.folderError, close: 'folder' };
  if (i.configError !== null) return { message: i.configError, close: 'config' };
  if (i.blocked !== null) return { message: i.blocked, action: i.canStartInFolder ? 'new-chat-in-folder' : undefined };
  if (i.setupMessage !== null) return { message: i.setupMessage, retry: 'config', retryLabel: 'Try again' };
  return null;
}
