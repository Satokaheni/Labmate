/** True when the reader is within 40 px of the bottom, so new content may pull them along. */
export function shouldStick(scrollTop: number, clientHeight: number, scrollHeight: number): boolean {
  return scrollHeight - scrollTop - clientHeight <= 40;
}

/** True at the bottom (2 px of slack for fractional scroll offsets on Retina). */
export function atBottom(scrollTop: number, clientHeight: number, scrollHeight: number): boolean {
  return scrollHeight - scrollTop - clientHeight <= 2;
}

/** Whether the view follows new content, the last scrollTop seen, and the height last pinned to. */
export interface Follow {
  stuck: boolean;
  top: number;
  height: number;
}

export const startFollow: Follow = { stuck: true, top: 0, height: -1 };

/** Why the view stopped following, with the geometry at that moment (for the harness). */
export interface Unstick {
  reason: 'wheel' | 'key' | 'touch' | 'scroll';
  top: number;
  prevTop: number;
  scrollHeight: number;
  clientHeight: number;
}

/** The reader asked to go up (wheel up, an up key, a touch drag down): stop following. */
export function readerUp(f: Follow): Follow {
  return f.stuck ? { ...f, stuck: false } : f;
}

/** Keys that scroll the view up. */
export function isUpKey(key: string, shift: boolean): boolean {
  return key === 'ArrowUp' || key === 'PageUp' || key === 'Home' || (key === ' ' && shift);
}

/**
 * A scroll event, ours or the reader's. At the bottom: follow. Above the last scrollTop: the reader
 * moved up, so stop following until they come back down to within 40 px of the bottom.
 */
export function onScrolled(f: Follow, scrollTop: number, clientHeight: number, scrollHeight: number): Follow {
  if (atBottom(scrollTop, clientHeight, scrollHeight)) return { ...f, stuck: true, top: scrollTop };
  if (scrollTop < f.top) return { ...f, stuck: false, top: scrollTop };
  if (!f.stuck && scrollTop > f.top && shouldStick(scrollTop, clientHeight, scrollHeight)) {
    return { ...f, stuck: true, top: scrollTop };
  }
  return { ...f, top: scrollTop };
}

/** After a commit: write scrollTop only while following and only when the content height changed. */
export function needsPin(f: Follow, scrollHeight: number): boolean {
  return f.stuck && scrollHeight !== f.height;
}

/** Record the scrollTop and height just pinned to. */
export function pinnedAt(f: Follow, scrollTop: number, scrollHeight: number): Follow {
  return { ...f, top: scrollTop, height: scrollHeight };
}
