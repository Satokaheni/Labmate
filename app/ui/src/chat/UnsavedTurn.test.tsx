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

  it('a turn the engine lists as unsaved says only what is sure', () => {
    render(<UnsavedTurn listed />);
    expect(screen.getByRole('note').textContent).toBe("This turn isn't saved in the chat, so the model won't remember it.");
  });
});

describe('under the end line of a turn', () => {
  it('a turn the live run closed unsaved keeps the sentence that names both causes', () => {
    const chat = chatOf(envelopes(fixture('clean').map((e) => e.event)));
    const turn = { ...chat.turns[chat.turns.length - 1], saved: false, unsavedBy: 'run' as const };
    const { container } = withApi(<TurnView turn={turn} running={false} />);
    expect(container.querySelector('[role="note"]')?.textContent).toMatch(/wasn't saved to the conversation/);
  });

  const clean = () => chatOf(envelopes(fixture('clean').map((e) => e.event)));
  const turnOf = (saved: boolean | undefined, drop?: (e: { type: string }) => boolean) => {
    const chat = drop ? chatOf(envelopes(fixture('clean').map((e) => e.event).filter((e) => !drop(e)))) : clean();
    return { ...chat.turns[chat.turns.length - 1], saved, unsavedBy: saved === false ? ('list' as const) : undefined };
  };

  it('a listed turn with an end has the one sentence right after it', () => {
    const { container } = withApi(<TurnView turn={turnOf(false)} running={false} />);
    const end = container.querySelector('[data-row="end"]') as HTMLElement;
    expect(end.nextElementSibling?.getAttribute('role')).toBe('note');
    expect(end.nextElementSibling?.textContent).toMatch(/isn't saved in the chat/);
  });

  it('a listed turn with no end has the same sentence, after "No end recorded"', () => {
    const { container } = withApi(<TurnView turn={turnOf(false, (e) => e.type === 'ended')} running={false} />);
    const end = container.querySelector('[data-row="end"]') as HTMLElement;
    expect(end.textContent).toBe('No end recorded');
    expect(end.nextElementSibling?.textContent).toMatch(/isn't saved in the chat/);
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
