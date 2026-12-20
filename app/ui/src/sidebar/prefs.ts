// What the sidebar remembers between runs: which groups are folded, its width, and whether it is a
// rail. Storage can be refused (private windows, a full disk), so every access is guarded: the view
// then just forgets the choice.

export const SIDEBAR_MIN = 264;
export const SIDEBAR_MAX = 420;
export const SIDEBAR_DEFAULT = 280;
export const RAIL_WIDTH = 56;
/** Arrow keys move the drag handle this far; Shift with an arrow moves it four times as far. */
const STEP = 8;

const FOLDED_KEY = 'labmate.foldedGroups';
const WIDTH_KEY = 'labmate.sidebarWidth';
const COLLAPSED_KEY = 'labmate.sidebarCollapsed';

function read(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function write(key: string, value: string): void {
  try {
    localStorage.setItem(key, value);
  } catch {
    // Not kept: the choice lasts until the window is closed.
  }
}

export function readFolded(): string[] {
  const raw = read(FOLDED_KEY);
  if (raw === null) return [];
  try {
    const value: unknown = JSON.parse(raw);
    return Array.isArray(value) && value.every((v) => typeof v === 'string') ? value : [];
  } catch {
    return [];
  }
}

export function writeFolded(folders: string[]): void {
  write(FOLDED_KEY, JSON.stringify(folders));
}

export function clampWidth(px: number): number {
  if (!Number.isFinite(px)) return SIDEBAR_DEFAULT;
  return Math.min(SIDEBAR_MAX, Math.max(SIDEBAR_MIN, Math.round(px)));
}

export function readWidth(): number {
  const raw = read(WIDTH_KEY);
  return raw === null ? SIDEBAR_DEFAULT : clampWidth(Number(raw));
}

export function writeWidth(px: number): void {
  write(WIDTH_KEY, String(clampWidth(px)));
}

/** The width after a key on the drag handle, or null when the key is not one it uses. */
export function stepWidth(px: number, key: string, shift: boolean): number | null {
  const step = shift ? STEP * 4 : STEP;
  switch (key) {
    case 'ArrowRight':
      return clampWidth(px + step);
    case 'ArrowLeft':
      return clampWidth(px - step);
    case 'Home':
      return SIDEBAR_MIN;
    case 'End':
      return SIDEBAR_MAX;
    default:
      return null;
  }
}

export function readCollapsed(): boolean {
  return read(COLLAPSED_KEY) === '1';
}

export function writeCollapsed(collapsed: boolean): void {
  write(COLLAPSED_KEY, collapsed ? '1' : '0');
}
