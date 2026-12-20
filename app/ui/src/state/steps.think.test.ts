import { describe, expect, it } from 'vitest';
import { apply } from './reducer';
import { emptyChat } from './types';
import { ev, turnStarted } from './storeHarness';
import type { UiEvent } from '../bindings/UiEvent';

const reply = (over: Partial<Extract<UiEvent, { type: 'model_reply' }>>): UiEvent => ({
  type: 'model_reply', summary: false, text: '', reasoning: 'thinking about it', calls: [], answer: null, elapsed_ms: 70000,
  prompt_tokens: 1, completion_tokens: 1, reasoning_tokens: 0, ...over,
});
const think = (over: Parameters<typeof reply>[0]) => {
  const chat = apply({ ...emptyChat('c'), running: true }, [ev('c', turnStarted()), ev('c', reply(over))]);
  return chat.turns[0].steps.find((s) => s.kind === 'think');
};

describe('the Think row\'s time', () => {
  it('is the whole call only when the reply has nothing but reasoning and calls', () => {
    const call = { id: 'a', name: 'shell', label: 'shell', detail: '', added: null, removed: null, arguments: '{}' };
    expect(think({ calls: [call] })).toMatchObject({ ms: 70000 });
    expect(think({})).toMatchObject({ ms: 70000 });
  });

  it('has no time when the reply also holds text or the answer, since the time would be theirs too', () => {
    expect(think({ text: 'Here is what I found.' })?.kind === 'think' && (think({ text: 'x' }) as { ms?: number }).ms).toBeUndefined();
    expect((think({ answer: 'done' }) as { ms?: number }).ms).toBeUndefined();
  });
});
