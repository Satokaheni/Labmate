import { describe, expect, it } from 'vitest';
import { isUpKey, needsPin, onScrolled, pinnedAt, readerUp, shouldStick, startFollow, stopFollow, type Follow } from './scroll';

// A 400 px viewport over 1400 px of content: the bottom is scrollTop 1000.
const CLIENT = 400;

function pinned(height = 1400): Follow {
  return pinnedAt(startFollow, height - CLIENT, height);
}

describe('shouldStick', () => {
  it('sticks_only_near_bottom', () => {
    expect(shouldStick(960, 400, 1400)).toBe(true);
    expect(shouldStick(500, 400, 1400)).toBe(false);
  });
});

describe('follow', () => {
  it('a slow upward scroll of 10 px unsticks, growth keeps it unstuck, the bottom sticks again', () => {
    let f = pinned();
    expect(f.stuck).toBe(true);
    f = onScrolled(f, 990, CLIENT, 1400); // the reader scrolled up 10 px: still within 40 px
    expect(f.stuck).toBe(false);
    expect(needsPin(f, 1500)).toBe(false); // content grows: no yank
    f = onScrolled(f, 990, CLIENT, 1500);
    expect(f.stuck).toBe(false);
    f = onScrolled(f, 1100, CLIENT, 1500); // back at the bottom
    expect(f.stuck).toBe(true);
    expect(needsPin(f, 1600)).toBe(true);
  });

  it('upward wheel, key or touch intent unsticks before any scroll event', () => {
    const f = readerUp(pinned());
    expect(f.stuck).toBe(false);
    expect(needsPin(f, 1500)).toBe(false);
    expect(isUpKey('ArrowUp', false)).toBe(true);
    expect(isUpKey('PageUp', false)).toBe(true);
    expect(isUpKey('Home', false)).toBe(true);
    expect(isUpKey(' ', true)).toBe(true);
    expect(isUpKey(' ', false)).toBe(false);
    expect(isUpKey('ArrowDown', false)).toBe(false);
  });

  it('scrolling back down near the bottom sticks again', () => {
    let f = onScrolled(pinned(), 700, CLIENT, 1400); // well up
    expect(f.stuck).toBe(false);
    f = onScrolled(f, 980, CLIENT, 1400); // moving down, within 40 px
    expect(f.stuck).toBe(true);
  });

  it('our own pin and a content shrink that clamps to the bottom keep it stuck', () => {
    let f = onScrolled(pinned(), 1000, CLIENT, 1400); // the scroll event from our own write
    expect(f.stuck).toBe(true);
    f = onScrolled(f, 800, CLIENT, 1200); // content shrank; the browser clamped scrollTop
    expect(f.stuck).toBe(true);
  });

  it('writes scrollTop only when following and the height changed', () => {
    expect(needsPin(startFollow, 400)).toBe(true); // first layout
    const f = pinned();
    expect(needsPin(f, 1400)).toBe(false); // same height: leave scrollTop alone
    expect(needsPin(f, 1422)).toBe(true);
  });
});

describe('pinning on either size', () => {
  it('a change in the scroller\'s own height pins too', () => {
    const f = pinnedAt(startFollow, 0, 1000, 800);
    expect(needsPin(f, 1000, 800)).toBe(false);
    expect(needsPin(f, 1000, 500)).toBe(true);
  });

  it('a reader who has stopped following is never pinned', () => {
    expect(needsPin(stopFollow(startFollow), 1000, 800)).toBe(false);
  });
});
