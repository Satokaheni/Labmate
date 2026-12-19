// Collects items and hands them over once per frame, in order. A burst of events becomes one
// state update, and the view repaints at most once for it.

export interface Batcher<T> {
  push(item: T): void;
  /** Hands over what is pending now, without waiting for the frame. */
  flush(): void;
}

const nextFrame = (cb: () => void) =>
  typeof requestAnimationFrame === 'function' ? requestAnimationFrame(() => cb()) : setTimeout(cb, 16);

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
