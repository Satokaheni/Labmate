// The one interface between the view and the app's engine. `tauri.ts` implements it with Tauri
// commands; `replay.ts` implements it from recorded runs. Nothing else in the view calls the
// engine, and nothing else imports @tauri-apps.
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

/** Receives a run's events, in batches. */
export type OnEvents = (events: UiEnvelope[]) => void;

export interface Api {
  bootstrap(): Promise<Bootstrap>;
  saveSettings(settings: Settings): Promise<Bootstrap>;
  checkModel(name: string): Promise<ModelCheck>;
  /** Starts a message. Resolves once the run has its session; events follow on `onEvents`. */
  sendMessage(args: StartArgs, onEvents: OnEvents): Promise<Started>;
  /** Follows a running conversation from the start of its turn. */
  attachRun(conversation: string, onEvents: OnEvents): Promise<void>;
  openConversation(conversation: string): Promise<ConversationView>;
  stopRun(conversation: string): Promise<boolean>;
  /** `command` is the command the approval card showed; the engine refuses an answer to any other. */
  answerApproval(conversation: string, callId: string, command: string, answer: AnswerChoice): Promise<void>;
  listConversations(): Promise<ConversationInfo[]>;
  renameConversation(conversation: string, title: string): Promise<void>;
  deleteConversation(conversation: string): Promise<void>;
  searchFiles(workspace: string, query: string): Promise<string[]>;
  openLink(url: string): Promise<void>;
  revealFolder(path: string): Promise<void>;
  /** The folder the user picked, or null when they cancelled. */
  chooseFolder(): Promise<string | null>;
  /** Writes one speed measurement. Only the meter calls it, and only in a replay that has `meter=1`. */
  recordMeter(measurement: Measurement): Promise<void>;
}
