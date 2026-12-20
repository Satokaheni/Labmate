// The Tauri implementation of `Api`. The only file in the view that imports @tauri-apps.
// Command arguments are camelCase here; Tauri maps them to the Rust parameters. Object fields
// (such as a start's `turn_budget`) keep the names the generated bindings give them.
import { Channel, invoke } from '@tauri-apps/api/core';
import { open } from '@tauri-apps/plugin-dialog';
import type { AnswerChoice } from '../bindings/AnswerChoice';
import type { Bootstrap } from '../bindings/Bootstrap';
import type { ConversationInfo } from '../bindings/ConversationInfo';
import type { ConversationView } from '../bindings/ConversationView';
import type { Measurement } from '../bindings/Measurement';
import type { ModelCheck } from '../bindings/ModelCheck';
import type { Settings } from '../bindings/Settings';
import type { Started } from '../bindings/Started';
import type { StartArgs } from '../bindings/StartArgs';
import type { UiEnvelope } from '../bindings/UiEnvelope';
import type { Api, OnEvents } from './types';

function channel(onEvents: OnEvents): Channel<UiEnvelope[]> {
  const events = new Channel<UiEnvelope[]>();
  events.onmessage = onEvents;
  return events;
}

export function createTauriApi(): Api {
  return {
    bootstrap: () => invoke<Bootstrap>('bootstrap'),
    saveSettings: (settings: Settings) => invoke<Bootstrap>('save_settings', { settings }),
    checkModel: (name: string) => invoke<ModelCheck>('check_model', { name }),
    sendMessage: (start: StartArgs, onEvents: OnEvents) =>
      invoke<Started>('send_message', { start, onEvent: channel(onEvents) }),
    attachRun: (conversation: string, onEvents: OnEvents) =>
      invoke<void>('attach_run', { conversation, onEvent: channel(onEvents) }),
    openConversation: (conversation: string) =>
      invoke<ConversationView>('open_conversation', { conversation }),
    stopRun: (conversation: string) => invoke<boolean>('stop_run', { conversation }),
    answerApproval: (conversation: string, callId: string, command: string, answer: AnswerChoice) =>
      invoke<void>('answer_approval', { conversation, callId, command, answer }),
    listConversations: () => invoke<ConversationInfo[]>('list_conversations'),
    renameConversation: (conversation: string, title: string) =>
      invoke<void>('rename_conversation', { conversation, title }),
    deleteConversation: (conversation: string) => invoke<void>('delete_conversation', { conversation }),
    searchFiles: (workspace: string, query: string) => invoke<string[]>('search_files', { workspace, query }),
    openLink: (url: string) => invoke<void>('open_link', { url }),
    revealFolder: (path: string) => invoke<void>('reveal_folder', { path }),
    recordMeter: (measurement: Measurement) => invoke<void>('record_meter', { measurement }),
    async chooseFolder() {
      const picked = await open({ directory: true, multiple: false });
      return typeof picked === 'string' ? picked : null;
    },
  };
}
