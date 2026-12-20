// Test helpers for the sidebar and the shell: a fake engine where every call is a spy, and the
// bootstrap it starts from. Tests render the window under it, so no test needs the Tauri bridge.
import { vi } from 'vitest';
import type { Api } from '../api/types';
import type { Bootstrap } from '../bindings/Bootstrap';
import type { ConfigState } from '../bindings/ConfigState';
import type { ConversationInfo } from '../bindings/ConversationInfo';
import type { ConversationView } from '../bindings/ConversationView';
import type { Settings } from '../bindings/Settings';
import type { Started } from '../bindings/Started';

export const READY: ConfigState = { state: 'ready', dir: '/cfg', models: [], default_model: 'm1', default_mode: 'workspace-write' };

export function info(id: string, patch: Partial<ConversationInfo> = {}): ConversationInfo {
  return { id, title: id, workspace: '/work/api', workspace_exists: true, model: 'm1', updated_at: 1000, turns: 1, ...patch };
}

export interface FakeEngine {
  list?: ConversationInfo[];
  running?: string[];
  config?: ConfigState;
  theme?: string;
  workspace?: string | null;
}

export function bootOf(f: FakeEngine = {}): Bootstrap {
  return {
    settings: { config_dir: null, workspace: f.workspace ?? null, model: null, turn_budget: null, mode: null, theme: f.theme ?? 'system' },
    config: f.config ?? READY,
    conversations: f.list ?? [],
    running: f.running ?? [],
    mac: false,
    replay: null,
  };
}

/** An engine whose every method is a spy. `over` replaces any of them. */
export function fakeApi(f: FakeEngine = {}, over: Partial<Api> = {}): Api {
  const boot = bootOf(f);
  return {
    bootstrap: vi.fn(async () => boot),
    saveSettings: vi.fn(async (settings: Settings) => ({ ...boot, settings })),
    checkModel: vi.fn(async () => ({ answers: true, detail: '' })),
    sendMessage: vi.fn((): Promise<Started> => new Promise(() => {})),
    attachRun: vi.fn(async () => {}),
    openConversation: vi.fn(async (id: string): Promise<ConversationView> => ({
      info: boot.conversations.find((c) => c.id === id) ?? info(id),
      events: [],
      blocked_reason: null,
      unsaved: [],
    })),
    stopRun: vi.fn(async () => true),
    answerApproval: vi.fn(async () => {}),
    listConversations: vi.fn(async () => boot.conversations),
    renameConversation: vi.fn(async () => {}),
    deleteConversation: vi.fn(async () => {}),
    searchFiles: vi.fn(async () => []),
    openLink: vi.fn(async () => {}),
    revealFolder: vi.fn(async () => {}),
    chooseFolder: vi.fn(async () => null),
    recordMeter: vi.fn(async () => {}),
    ...over,
  };
}
