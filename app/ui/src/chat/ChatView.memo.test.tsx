// @vitest-environment jsdom
// Port of the spike's memo test: a finished turn is not drawn again while the live answer grows.
// UserBubble is not memoised, so it draws exactly when its turn draws.
import { render } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import type { Chat } from '../state/types';
import { chatOf, envelopes, turnStarted } from './testing';

const renders = vi.hoisted(() => new Map<string, number>());
vi.mock('./UserBubble', () => ({
  UserBubble: ({ text }: { text: string }) => {
    renders.set(text, (renders.get(text) ?? 0) + 1);
    return <div>{text}</div>;
  },
}));

const { ChatView } = await import('./ChatView');

describe('history memo', () => {
  it('finished turns do not re-render while the live answer grows', () => {
    const base = chatOf([
      ...envelopes([turnStarted('first goal'), { type: 'answer_delta', text: 'First answer.' }], 1),
      ...envelopes([turnStarted('second goal')], 2),
    ]);
    // As the reducer builds it: a turn that did not change keeps its object.
    const live = (text: string): Chat => ({ ...base, turns: [base.turns[0], { ...base.turns[1], answer: text }] });
    renders.clear();
    const view = render(<ChatView chat={live('')} />);
    expect(renders.get('first goal')).toBe(1);
    for (let i = 1; i <= 5; i++) view.rerender(<ChatView chat={live('word '.repeat(i))} />);
    expect(renders.get('first goal')).toBe(1);
    expect(renders.get('second goal')).toBeGreaterThan(1);
  });
});
