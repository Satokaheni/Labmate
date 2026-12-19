import { describe, expect, it } from 'vitest';
import { createBatcher } from './batcher';

// A scheduler the test runs by hand: each frame is a callback held until `runFrame`.
function manualFrames() {
  const frames: Array<() => void> = [];
  return {
    schedule: (cb: () => void) => frames.push(cb),
    runFrame: () => {
      const pending = frames.splice(0);
      pending.forEach((cb) => cb());
    },
    count: () => frames.length,
  };
}

describe('createBatcher', () => {
  it('delivers everything pushed before a frame, in order, in one flush', () => {
    const frames = manualFrames();
    const seen: number[][] = [];
    const batcher = createBatcher<number>((items) => seen.push(items), frames.schedule);
    batcher.push(1);
    batcher.push(2);
    batcher.push(3);
    expect(seen).toEqual([]);
    frames.runFrame();
    expect(seen).toEqual([[1, 2, 3]]);
  });

  it('asks for one frame at a time, however many items arrive', () => {
    const frames = manualFrames();
    const batcher = createBatcher<number>(() => {}, frames.schedule);
    batcher.push(1);
    batcher.push(2);
    expect(frames.count()).toBe(1);
  });

  it('an item pushed during a flush waits for the next frame', () => {
    const frames = manualFrames();
    const seen: number[][] = [];
    const batcher = createBatcher<number>((items) => {
      seen.push(items);
      if (items[0] === 1) batcher.push(2);
    }, frames.schedule);
    batcher.push(1);
    frames.runFrame();
    expect(seen).toEqual([[1]]);
    frames.runFrame();
    expect(seen).toEqual([[1], [2]]);
  });

  it('flush delivers what is pending at once and does nothing when empty', () => {
    const frames = manualFrames();
    const seen: number[][] = [];
    const batcher = createBatcher<number>((items) => seen.push(items), frames.schedule);
    batcher.flush();
    expect(seen).toEqual([]);
    batcher.push(7);
    batcher.flush();
    expect(seen).toEqual([[7]]);
    frames.runFrame();
    expect(seen).toEqual([[7]]);
  });
});
