// @vitest-environment jsdom
// A drawing error in the answer or in a text step never takes the rest of the turn with it.
import { cleanup, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fixture } from '../state/testing';
import { TurnView } from './TurnView';
import { chatOf, withApi } from './testing';

vi.mock('./Markdown', () => ({
  Markdown: ({ text }: { text: string }) => {
    if (text.includes('BOOM')) throw new Error('cannot draw');
    return <p>{text}</p>;
  },
}));

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

function turnWith(answer: string, stepText: string) {
  const turn = chatOf(fixture('stream')).turns[0];
  return { ...turn, answer, steps: [...turn.steps, { kind: 'text' as const, text: stepText, live: false }] };
}

describe('a turn with a text that cannot be drawn', () => {
  it('keeps its tool rows, and shows the answer raw', () => {
    vi.spyOn(console, 'error').mockImplementation(() => {});
    const turn = turnWith('BOOM the answer', 'A fine step.');
    const { container } = withApi(<TurnView turn={turn} running={false} />);
    expect(container.querySelectorAll('[data-row="tool"]').length).toBeGreaterThan(0);
    expect(screen.getByText("This text couldn't be drawn.")).toBeTruthy();
    expect(screen.getByText('BOOM the answer')).toBeTruthy();
    expect(screen.getByText('A fine step.')).toBeTruthy();
  });

  it('shows only the failing step raw, and keeps the answer and the rows', () => {
    vi.spyOn(console, 'error').mockImplementation(() => {});
    const turn = turnWith('A fine answer.', 'BOOM the step');
    const { container } = withApi(<TurnView turn={turn} running={false} />);
    expect(container.querySelectorAll('[data-row="tool"]').length).toBeGreaterThan(0);
    expect(screen.getByText('BOOM the step')).toBeTruthy();
    expect(screen.getByText('A fine answer.')).toBeTruthy();
    expect(container.querySelectorAll('[data-row="unreadable"]').length).toBe(1);
  });
});
