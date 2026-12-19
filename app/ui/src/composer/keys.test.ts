import { describe, expect, it } from 'vitest';
import { escapeKey, enterKey, recallKey, sendable } from './keys';

const enter = { key: 'Enter', shiftKey: false, isComposing: false, keyCode: 13 };

describe('enterKey', () => {
  it('sends on Enter when there is text', () => {
    expect(enterKey(enter, 'hello')).toBe('send');
  });

  it('adds a line on Shift+Enter and sends nothing', () => {
    expect(enterKey({ ...enter, shiftKey: true }, 'hello')).toBe('newline');
  });

  it('does nothing on Enter while an input method is composing', () => {
    expect(enterKey({ ...enter, isComposing: true }, 'かな')).toBe('ignore');
  });

  it('does nothing on the second Enter WebKit sends for an input method (keyCode 229)', () => {
    expect(enterKey({ ...enter, keyCode: 229 }, 'かな')).toBe('ignore');
  });

  it('never sends an empty or blank message', () => {
    expect(enterKey(enter, '')).toBe('ignore');
    expect(enterKey(enter, '   \n ')).toBe('ignore');
    expect(sendable('  ')).toBe(false);
    expect(sendable('x')).toBe(true);
  });
});

describe('escapeKey', () => {
  it('stops on the second Esc within 600 ms', () => {
    const first = escapeKey(null, 1000);
    expect(first).toEqual({ stop: false, at: 1000 });
    expect(escapeKey(first.at, 1500)).toEqual({ stop: true, at: null });
  });

  it('does not stop when the second Esc comes after 600 ms', () => {
    const first = escapeKey(null, 1000);
    expect(escapeKey(first.at, 1601).stop).toBe(false);
  });

  it('needs two presses again after a stop', () => {
    const stopped = escapeKey(1000, 1100);
    expect(stopped.stop).toBe(true);
    expect(escapeKey(stopped.at, 1200).stop).toBe(false);
  });
});

describe('recallKey', () => {
  it('recalls the last message on Up in an empty box', () => {
    expect(recallKey({ key: 'ArrowUp', isComposing: false }, '')).toBe(true);
  });

  it('leaves Up alone when there is text, or while composing', () => {
    expect(recallKey({ key: 'ArrowUp', isComposing: false }, 'draft')).toBe(false);
    expect(recallKey({ key: 'ArrowUp', isComposing: true }, '')).toBe(false);
    expect(recallKey({ key: 'ArrowDown', isComposing: false }, '')).toBe(false);
  });
});
