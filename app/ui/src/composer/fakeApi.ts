// A fake engine for the input box tests: every call is a spy, and the answers are set per test.
import { vi, type Mock } from 'vitest';
import type { Api } from '../api/types';
import type { Bootstrap } from '../bindings/Bootstrap';
import type { ConversationInfo } from '../bindings/ConversationInfo';

export const MODELS = [
  { name: 'qwen38-27b', provider: 'openai', context_window: 65000, turn_budget: 2048, can_set_budget: true },
  { name: 'claude', provider: 'claude_cli', context_window: 200000, turn_budget: 2048, can_set_budget: false },
];

export function boot(over: Partial<Bootstrap> = {}): Bootstrap {
  return {
    settings: { config_dir: null, workspace: '/work', model: null, turn_budget: null, mode: null, theme: 'system' },
    config: { state: 'ready', dir: '/cfg', models: MODELS, default_model: 'qwen38-27b', default_mode: 'workspace-write' },
    conversations: [],
    running: [],
    mac: false,
    replay: null,
    ...over,
  } as Bootstrap;
}

export function info(over: Partial<ConversationInfo> = {}): ConversationInfo {
  return { id: 'c1', title: 'Fix it', workspace: '/work', workspace_exists: true, model: 'qwen38-27b', updated_at: 0, turns: 0, ...over };
}

export type MockedApi = { [K in keyof Api]: Mock<Api[K]> };

export function fakeApi(over: Partial<Record<keyof Api, unknown>> = {}): MockedApi {
  const api = {
    bootstrap: vi.fn(async () => boot()),
    saveSettings: vi.fn(async () => boot()),
    checkModel: vi.fn(async () => ({ answers: true, detail: 'Answers.' })),
    sendMessage: vi.fn(async () => ({ conversation: 'c1', session: 's1', turn: 1 })),
    attachRun: vi.fn(async () => {}),
    openConversation: vi.fn(async () => ({ info: info(), events: [], blocked_reason: null, unsaved: [] })),
    stopRun: vi.fn(async () => true),
    answerApproval: vi.fn(async () => {}),
    listConversations: vi.fn(async () => []),
    renameConversation: vi.fn(async () => {}),
    deleteConversation: vi.fn(async () => {}),
    searchFiles: vi.fn(async () => ['src/lib.rs', 'src/main.rs']),
    openLink: vi.fn(async () => {}),
    revealFolder: vi.fn(async () => {}),
    chooseFolder: vi.fn(async () => '/picked'),
    ...over,
  };
  return api as unknown as MockedApi;
}
