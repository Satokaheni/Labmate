import { describe, expect, it } from 'vitest';
import { gateVerdict } from './gate';

// Sixty frames at 16 ms, with the given slow ones added to the end. Enough fast frames that one
// slow frame does not reach the p95.
const steady = (...slow: number[]) => [...Array(60).fill(16), ...slow];

const good = { visible: true, focused: true, answerComplete: true };

describe('gateVerdict', () => {
  it('passes a steady run with the answer complete', () => {
    const v = gateVerdict({ frameMs: steady(), ...good });
    expect(v.pass).toBe(true);
    expect(v.reason).toBe('');
    expect(v.frames).toBe(60);
    expect(v.p50).toBe(16);
  });

  it('passes at exactly the limits: p95 of 20, a longest frame of 100, three frames over 50', () => {
    // 20 frames: the 19th is the nearest-rank p95, so it must be 20 ms.
    const frames = [...Array(17).fill(16), 20, 20, 20];
    const v = gateVerdict({ frameMs: frames, ...good });
    expect(v.p95).toBe(20);
    expect(v.pass).toBe(true);

    const longest = gateVerdict({ frameMs: steady(100), ...good });
    expect(longest.longest).toBe(100);
    expect(longest.over100).toBe(0);
    expect(longest.pass).toBe(true);

    const three = gateVerdict({ frameMs: steady(51, 51, 51), ...good });
    expect(three.over50).toBe(3);
    expect(three.pass).toBe(true);
  });

  it('fails one over each limit', () => {
    // p95 21 ms: the 20th of 20 frames is 21 and the 19th is 21.
    const p95 = gateVerdict({ frameMs: [...Array(15).fill(16), 21, 21, 21, 21, 21], ...good });
    expect(p95.p95).toBe(21);
    expect(p95.pass).toBe(false);
    expect(p95.reason).toContain('p95');

    const longest = gateVerdict({ frameMs: steady(100.1), ...good });
    expect(longest.over100).toBe(1);
    expect(longest.pass).toBe(false);
    expect(longest.reason).toContain('longest');

    const four = gateVerdict({ frameMs: steady(51, 51, 51, 51), ...good });
    expect(four.over50).toBe(4);
    expect(four.pass).toBe(false);
    expect(four.reason).toContain('over 50');
  });

  it('fails when the answer is not complete', () => {
    const v = gateVerdict({ frameMs: steady(), visible: true, focused: true, answerComplete: false });
    expect(v.pass).toBe(false);
    expect(v.reason).toContain('answer');
  });

  it('fails an empty list of frames, with the reason', () => {
    const v = gateVerdict({ frameMs: [], ...good });
    expect(v.frames).toBe(0);
    expect(v.pass).toBe(false);
    expect(v.reason).toContain('no frames');
  });

  it('fails a run that lost focus, even with fast frames', () => {
    const v = gateVerdict({ frameMs: steady(), visible: true, focused: false, answerComplete: true });
    expect(v.pass).toBe(false);
    expect(v.reason).toContain('focused');
  });

  it('fails a run that was hidden', () => {
    const v = gateVerdict({ frameMs: steady(), visible: false, focused: true, answerComplete: true });
    expect(v.pass).toBe(false);
    expect(v.reason).toContain('visible');
  });
});
