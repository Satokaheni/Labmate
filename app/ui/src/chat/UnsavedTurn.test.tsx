// @vitest-environment jsdom
import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { fixture } from '../state/testing';
import { UnsavedTurn } from './UnsavedTurn';
import { TurnView } from './TurnView';
import { chatOf, envelopes, withApi } from './testing';

afterEach(cleanup);

describe('the unsaved-turn line', () => {
  it('says what may have happened, in the warning colour', () => {
    render(<UnsavedTurn />);
    const line = screen.getByRole('note');
    expect(line.textContent).toBe("This turn wasn't saved to the conversation. It may have been continued somewhere else, or the store couldn't be written.");
    expect(line.className).toMatch(/unsaved/);
  });

  it('a turn with no end says it was cut off', () => {
    render(<UnsavedTurn cutOff />);
    expect(screen.getByRole('note').textContent).toBe("This turn was cut off before it was saved, so the model won't remember it.");
  });
});

describe('under the end line of a turn', () => {
  const clean = () => chatOf(envelopes(fixture('clean').map((e) => e.event)));
  const turnOf = (saved: boolean | undefined, drop?: (e: { type: string }) => boolean) => {
    const chat = drop ? chatOf(envelopes(fixture('clean').map((e) => e.event).filter((e) => !drop(e)))) : clean();
    return { ...chat.turns[chat.turns.length - 1], saved };
  };

  it('an unsaved turn with an end has the line right after it', () => {
    const { container } = withApi(<TurnView turn={turnOf(false)} running={false} />);
    const end = container.querySelector('[data-row="end"]') as HTMLElement;
    expect(end.nextElementSibling?.getAttribute('role')).toBe('note');
    expect(end.nextElementSibling?.textContent).toMatch(/wasn't saved/);
  });

  it('an unsaved turn with no end says it was cut off, after "No end recorded"', () => {
    const { container } = withApi(<TurnView turn={turnOf(false, (e) => e.type === 'ended')} running={false} />);
    const end = container.querySelector('[data-row="end"]') as HTMLElement;
    expect(end.textContent).toBe('No end recorded');
    expect(end.nextElementSibling?.textContent).toMatch(/cut off before it was saved/);
  });

  it('a saved turn, and one with no word on it, have no line', () => {
    for (const saved of [true, undefined]) {
      const { container, unmount } = withApi(<TurnView turn={turnOf(saved)} running={false} />);
      expect(container.querySelector('[role="note"]')).toBeNull();
      unmount();
    }
  });

  it('a turn still running has no line', () => {
    const { container } = withApi(<TurnView turn={turnOf(false)} running />);
    expect(container.querySelector('[role="note"]')).toBeNull();
  });
});
