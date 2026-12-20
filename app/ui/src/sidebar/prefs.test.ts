// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { RAIL_WIDTH, SIDEBAR_DEFAULT, SIDEBAR_MAX, SIDEBAR_MIN, clampWidth, readCollapsed, readFolded, readWidth, stepWidth, writeCollapsed, writeFolded, writeWidth } from './prefs';

beforeEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
});

describe('folded groups', () => {
  it('nothing stored: no group is folded', () => {
    expect(readFolded()).toEqual([]);
  });

  it('what is written is read back', () => {
    writeFolded(['/w/api', '/w/old']);
    expect(readFolded()).toEqual(['/w/api', '/w/old']);
  });

  it('a corrupt value reads as nothing folded', () => {
    localStorage.setItem('labmate.foldedGroups', '{not json');
    expect(readFolded()).toEqual([]);
    localStorage.setItem('labmate.foldedGroups', '{"a":1}');
    expect(readFolded()).toEqual([]);
  });

  it('storage that throws neither breaks reading nor writing', () => {
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
      throw new Error('denied');
    });
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new Error('denied');
    });
    expect(readFolded()).toEqual([]);
    expect(() => writeFolded(['/w/api'])).not.toThrow();
  });
});

describe('sidebar width', () => {
  it('clamps to the range the drag allows', () => {
    expect(clampWidth(100)).toBe(SIDEBAR_MIN);
    expect(clampWidth(999)).toBe(SIDEBAR_MAX);
    expect(clampWidth(300)).toBe(300);
    expect(clampWidth(Number.NaN)).toBe(SIDEBAR_DEFAULT);
  });

  it('reads back what was written, clamped, and falls back to the default', () => {
    expect(readWidth()).toBe(SIDEBAR_DEFAULT);
    writeWidth(400);
    expect(readWidth()).toBe(400);
    localStorage.setItem('labmate.sidebarWidth', 'wide');
    expect(readWidth()).toBe(SIDEBAR_DEFAULT);
    localStorage.setItem('labmate.sidebarWidth', '9000');
    expect(readWidth()).toBe(SIDEBAR_MAX);
  });

  it('arrow keys move it by 8 px, with Shift by 32; Home and End go to the ends', () => {
    expect(stepWidth(300, 'ArrowRight', false)).toBe(308);
    expect(stepWidth(300, 'ArrowLeft', false)).toBe(292);
    expect(stepWidth(300, 'ArrowRight', true)).toBe(332);
    expect(stepWidth(300, 'Home', false)).toBe(SIDEBAR_MIN);
    expect(stepWidth(300, 'End', false)).toBe(SIDEBAR_MAX);
    expect(stepWidth(300, 'a', false)).toBeNull();
  });

  it('stays inside the range at the ends', () => {
    expect(stepWidth(SIDEBAR_MAX, 'ArrowRight', false)).toBe(SIDEBAR_MAX);
    expect(stepWidth(SIDEBAR_MIN, 'ArrowLeft', false)).toBe(SIDEBAR_MIN);
  });
});

describe('collapsed rail', () => {
  it('is remembered, and not collapsed by default', () => {
    expect(readCollapsed()).toBe(false);
    writeCollapsed(true);
    expect(readCollapsed()).toBe(true);
  });

  it('the rail is narrower than any drawn sidebar', () => {
    expect(RAIL_WIDTH).toBeLessThan(SIDEBAR_MIN);
  });
});
