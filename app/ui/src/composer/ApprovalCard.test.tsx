// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { readFileSync } from 'node:fs';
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

  it('Stop the run has the same 300 ms guard, and ignores a second click of a double click', () => {
    vi.useFakeTimers();
    const { onStop } = card(shell());
    fireEvent.click(screen.getByRole('button', { name: 'Stop the run' }));
    expect(onStop).not.toHaveBeenCalled();
    pastGuard();
    fireEvent.click(screen.getByRole('button', { name: 'Stop the run' }), { detail: 2 });
    expect(onStop).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Stop the run' }), { detail: 1 });
    expect(onStop).toHaveBeenCalledTimes(1);
  });

  it('a command written right to left is drawn in the order it runs', () => {
    const css = readFileSync('src/composer/notices.module.css', 'utf8');
    const rule = /\.command\s*\{([^}]*)\}/.exec(css)?.[1] ?? '';
    expect(rule).toContain('direction: ltr');
    expect(rule).toContain('unicode-bidi: bidi-override');
  });

  it('measures again when the card changes width, not only when the window does', () => {
    const seen: ResizeObserverCallback[] = [];
    vi.stubGlobal('ResizeObserver', class { constructor(cb: ResizeObserverCallback) { seen.push(cb); } observe() {} disconnect() {} unobserve() {} });
    card(shell());
    expect(seen.length).toBeGreaterThan(0);
    vi.unstubAllGlobals();
  });

  it('Stop the run stops the run from the card', () => {
    vi.useFakeTimers();
    const { onStop } = card(shell());
    pastGuard();
    fireEvent.click(screen.getByRole('button', { name: 'Stop the run' }));
    expect(onStop).toHaveBeenCalledTimes(1);
  });
});
