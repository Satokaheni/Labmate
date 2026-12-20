import { beforeEach, describe, expect, it, vi } from 'vitest';

// The real invoke is replaced by a recorder, so the test checks the names and shapes that the
// Rust commands receive: command arguments in camelCase, object fields as the bindings name them.
const calls: Array<{ command: string; args: Record<string, unknown> }> = [];
const dialog = { result: null as string | string[] | null };

vi.mock('@tauri-apps/api/core', () => {
  class Channel<T> {
    onmessage: (message: T) => void = () => {};
  }
  return {
    Channel,
    invoke: async (command: string, args: Record<string, unknown> = {}) => {
      calls.push({ command, args });
      return undefined;
    },
  };
});

vi.mock('@tauri-apps/plugin-dialog', () => ({
  open: async () => dialog.result,
}));

import { createTauriApi } from './tauri';

beforeEach(() => {
  calls.length = 0;
  dialog.result = null;
});

describe('the Tauri API', () => {
  it('answers an approval with the conversation, call, command and answer', async () => {
    await createTauriApi().answerApproval('c1', 'a1', 'rm -rf build', 'allow_once');
    expect(calls).toEqual([
      { command: 'answer_approval', args: { conversation: 'c1', callId: 'a1', command: 'rm -rf build', answer: 'allow_once' } },
    ]);
  });

  it('sends a message with the start arguments as the bindings name them, and a channel for events', async () => {
    const start = { conversation: null, workspace: '/w', goal: 'Hi', model: 'm1', turn_budget: 12, mode: 'read-only' as const };
    await createTauriApi().sendMessage(start, () => {});
    expect(calls[0].command).toBe('send_message');
    expect(calls[0].args.start).toEqual(start);
    expect(calls[0].args.onEvent).toBeDefined();
  });

  it('saves settings whole, with the fields as the bindings name them', async () => {
    const settings = { config_dir: null, workspace: '/w', model: null, turn_budget: null, mode: null, theme: 'dark' };
    await createTauriApi().saveSettings(settings);
    expect(calls).toEqual([{ command: 'save_settings', args: { settings } }]);
  });

  it('attaches, opens and stops by conversation id', async () => {
    const api = createTauriApi();
    await api.attachRun('c1', () => {});
    await api.openConversation('c1');
    await api.stopRun('c1');
    expect(calls.map((c) => [c.command, c.args.conversation ?? c.args.id])).toEqual([
      ['attach_run', 'c1'],
      ['open_conversation', 'c1'],
      ['stop_run', 'c1'],
    ]);
  });

  it('records one speed measurement through the meter command, with its fields as the bindings name them', async () => {
    const measurement = { run: 'stream&rate=100&history=30', frame_ms: [16, 17], visible: true, focused: true, first_frame_at_ms: 1, answer_complete_at_ms: 2 };
    await createTauriApi().recordMeter(measurement);
    expect(calls).toEqual([{ command: 'record_meter', args: { measurement } }]);
  });

  it('a folder picked in the dialog is its path; a cancelled dialog is null', async () => {
    dialog.result = '/picked';
    expect(await createTauriApi().chooseFolder()).toBe('/picked');
    dialog.result = null;
    expect(await createTauriApi().chooseFolder()).toBeNull();
  });
});
