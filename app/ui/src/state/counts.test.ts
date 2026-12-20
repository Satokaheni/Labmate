// The end line counts what the rows show. Every recorded run, live and reopened.
import { describe, expect, it } from 'vitest';
import { fixture } from './testing';
import { apply } from './reducer';
import { emptyChat } from './types';

const NAMES = ['clean', 'guard', 'failed-tool', 'approval', 'blocked', 'stream', 'model_error'] as const;

describe.each(NAMES)('the %s run', (name) => {
  const chat = apply({ ...emptyChat('c'), running: true }, fixture(name));

  it('counts the tool rows and nothing else as tool calls', () => {
    for (const t of chat.turns) {
      if (!t.end) continue;
      const rows = t.steps.filter((s) => s.kind === 'tool').length;
      expect({ name, session: t.session, counted: t.end.toolCalls }).toEqual({ name, session: t.session, counted: rows });
    }
  });

  it('counts the guard rows that say refused or sent back as refusals', () => {
    for (const t of chat.turns) {
      if (!t.end) continue;
      const refused = t.steps.filter((s) => s.kind === 'guard' && ['refuse', 'block', 'deny'].includes(s.action)).length;
      expect(t.end.guardRefusals).toBe(refused);
    }
  });
});
