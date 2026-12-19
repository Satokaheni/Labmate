// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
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

describe('a page that does not run frames', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    Reflect.deleteProperty(document, 'hidden');
  });

  it('a frame that never comes is covered by the visibility change that follows', () => {
    vi.stubGlobal('requestAnimationFrame', () => 0);
    const seen: number[][] = [];
    const batcher = createBatcher<number>((items) => seen.push(items));
    batcher.push(1);
    expect(seen).toEqual([]);
    document.dispatchEvent(new Event('visibilitychange'));
    expect(seen).toEqual([[1]]);
    batcher.flush();
    expect(seen).toEqual([[1]]);
  });

  it('with a frame at 16.7 ms, the frame delivers the batch and the timer delivers nothing', async () => {
    let frame: (() => void) | null = null;
    vi.stubGlobal('requestAnimationFrame', (cb: () => void) => {
      frame = cb;
      return 1;
    });
    const seen: number[][] = [];
    createBatcher<number>((items) => seen.push(items)).push(3);
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(seen).toEqual([]);
    frame!();
    expect(seen).toEqual([[3]]);
    await new Promise((resolve) => setTimeout(resolve, 150));
    expect(seen).toEqual([[3]]);
  });

  it('a visible page whose frame never comes still delivers, on a timer', async () => {
    vi.stubGlobal('requestAnimationFrame', () => 0);
    const seen: number[][] = [];
    createBatcher<number>((items) => seen.push(items)).push(3);
    await new Promise((resolve) => setTimeout(resolve, 150));
    expect(seen).toEqual([[3]]);
  });

  it('with the page hidden, items are delivered on a timer and no frame is asked for', async () => {
    const frame = vi.fn(() => 0);
    vi.stubGlobal('requestAnimationFrame', frame);
    Object.defineProperty(document, 'hidden', { configurable: true, get: () => true });
    const seen: number[][] = [];
    createBatcher<number>((items) => seen.push(items)).push(7);
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(seen).toEqual([[7]]);
    expect(frame).not.toHaveBeenCalled();
  });
});
