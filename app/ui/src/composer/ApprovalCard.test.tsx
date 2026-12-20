// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ApprovalCard } from './ApprovalCard';
import type { Approval } from '../state/types';

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

const shell = (over: Partial<Approval> = {}): Approval => ({
  callId: 'k1',
  tool: 'shell',
  command: 'cargo test --workspace',
  folder: '/work/app',
  covers: 'cargo',
  ...over,
});

function card(approval: Approval, onAnswer = vi.fn(async () => true), onStop = vi.fn()) {
  render(<ApprovalCard approval={approval} onAnswer={onAnswer} onStop={onStop} />);
  return { onAnswer, onStop };
}

/** Lets the 300 ms guard pass, as a person's second click would. */
function pastGuard() {
  act(() => {
    vi.advanceTimersByTime(300);
  });
}

describe('ApprovalCard', () => {
  it('says what will run, where, and offers the three answers', () => {
    card(shell());
    const dialog = screen.getByRole('alertdialog', { name: 'Waiting for your approval' });
    expect(dialog.textContent).toContain('cargo test --workspace');
    expect(dialog.textContent).toContain('in /work/app');
    expect(screen.getByRole('button', { name: 'Reject' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Allow once' })).toBeTruthy();
    expect(screen.getByRole('button', { name: /Always allow/ }).textContent).toContain('any cargo command in this chat');
  });

  it('nothing has focus when it appears', () => {
    card(shell());
    expect(document.activeElement).toBe(document.body);
  });

  it('shows the whole command, however long', () => {
    const long = Array.from({ length: 14 }, (_, i) => `echo line ${i + 1}`).join(' && \\\n');
    card(shell({ command: long }));
    expect(screen.getByTestId('command').textContent).toBe(long);
  });

  it('says this exact command when nothing wider is offered', () => {
    card(shell({ covers: null }));
    expect(screen.getByRole('button', { name: /Always allow/ }).textContent).toContain('this exact command in this chat');
  });

  it('ignores clicks for the first 300 ms', () => {
    vi.useFakeTimers();
    const { onAnswer } = card(shell());
    fireEvent.click(screen.getByRole('button', { name: 'Allow once' }));
    expect(onAnswer).not.toHaveBeenCalled();
    pastGuard();
    fireEvent.click(screen.getByRole('button', { name: 'Allow once' }));
    expect(onAnswer).toHaveBeenCalledWith('allow_once');
  });

  it('disables all three answers while the answer is on its way, and keeps them off once it is taken', async () => {
    vi.useFakeTimers();
    let finish = (_taken: boolean) => {};
    const onAnswer = vi.fn(() => new Promise<boolean>((resolve) => (finish = resolve)));
    card(shell(), onAnswer);
    pastGuard();
    fireEvent.click(screen.getByRole('button', { name: 'Reject' }));
    for (const name of [/^Reject$/, /^Allow once$/, /^Always allow/]) {
      expect((screen.getByRole('button', { name }) as HTMLButtonElement).disabled).toBe(true);
    }
    await act(async () => finish(true));
    expect((screen.getByRole('button', { name: 'Reject' }) as HTMLButtonElement).disabled).toBe(true);
  });

  it('the buttons come back when the answer was not taken', async () => {
    vi.useFakeTimers();
    let finish = (_taken: boolean) => {};
    const onAnswer = vi.fn(() => new Promise<boolean>((resolve) => (finish = resolve)));
    card(shell(), onAnswer);
    pastGuard();
    fireEvent.click(screen.getByRole('button', { name: 'Reject' }));
    await act(async () => finish(false));
    expect((screen.getByRole('button', { name: 'Reject' }) as HTMLButtonElement).disabled).toBe(false);
  });

  it('Stop the run stops the run from the card', () => {
    const { onStop } = card(shell());
    fireEvent.click(screen.getByRole('button', { name: 'Stop the run' }));
    expect(onStop).toHaveBeenCalledTimes(1);
  });
});
