// Collects items and hands them over once per frame, in order. A burst of events becomes one
// state update, and the view repaints at most once for it.

export interface Batcher<T> {
  push(item: T): void;
  /** Hands over what is pending now, without waiting for the frame. */
  flush(): void;
}

// A hidden page runs no frames, and a visible one may not run them for a while (an unfocused window),
// so a timer is the bound: whichever of the frame and the timer comes first runs the batch, once.
// A frame at 60 Hz is 16.7 ms, so a shorter timer would beat it and drift off the paint. The timer is
// only for a frame that never comes.
const FALLBACK_MS = 100;
const nextFrame = (cb: () => void) => {
  if (typeof document !== 'undefined' && document.hidden) {
    setTimeout(cb, 0);
    return;
  }
  let ran = false;
  const once = () => {
    if (!ran) {
      ran = true;
      cb();
    }
  };
  if (typeof requestAnimationFrame === 'function') requestAnimationFrame(() => once());
  setTimeout(once, FALLBACK_MS);
};

export function createBatcher<T>(
  deliver: (items: T[]) => void,
  schedule: (cb: () => void) => void = nextFrame,
): Batcher<T> {
  let pending: T[] = [];
  let scheduled = false;
  const run = () => {
    scheduled = false;
    if (pending.length === 0) return;
    const items = pending;
    pending = [];
    deliver(items);
  };
  // A frame asked for may never come (the window was hidden meanwhile): flush when the page shows again.
  if (typeof document !== 'undefined') document.addEventListener('visibilitychange', run);
  return {
    push(item) {
      pending.push(item);
      if (!scheduled) {
        scheduled = true;
        schedule(run);
      }
    },
    flush: run,
  };
}
