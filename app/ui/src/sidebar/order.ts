// The chats in the sidebar: grouped by folder, newest first. Order comes from `updated_at` only, so
// a running chat does not move until the list says it changed.
import type { ConversationInfo } from '../bindings/ConversationInfo';

export interface FolderGroup {
  /** The folder's full path; '' for a chat with no folder. */
  folder: string;
  /** The short name the group shows. */
  label: string;
  /** The newest `updated_at` in the group. */
  newest: number;
  chats: ConversationInfo[];
}

const NO_FOLDER = 'No folder';

/** A folder without its trailing separators, so `/w/api` and `/w/api/` are one folder; the root stays `/`. */
export function normalizeFolder(path: string): string {
  const trimmed = path.replace(/[\\/]+$/, '');
  return trimmed === '' && path !== '' ? path[0] : trimmed;
}

function parts(path: string): string[] {
  return path.split(/[\\/]+/).filter((p) => p !== '');
}

function tail(path: string, depth: number): string {
  return parts(path).slice(-depth).join('/');
}

/**
 * Each folder's short label: its last part. Two folders with the same label add their parent part,
 * and so on, until the labels differ or the path runs out.
 */
export function folderLabels(folders: string[]): Map<string, string> {
  const depth = new Map(folders.map((f) => [f, 1]));
  for (;;) {
    const names = folders.map((f) => tail(f, depth.get(f) ?? 1));
    const counts = new Map<string, number>();
    for (const n of names) counts.set(n, (counts.get(n) ?? 0) + 1);
    let changed = false;
    folders.forEach((f, i) => {
      const d = depth.get(f) ?? 1;
      if ((counts.get(names[i]) ?? 0) > 1 && d < parts(f).length) {
        depth.set(f, d + 1);
        changed = true;
      }
    });
    if (!changed) break;
  }
  // The root has no part to show: it is labelled with its own path.
  return new Map(folders.map((f) => [f, tail(f, depth.get(f) ?? 1) || f]));
}

/** Newest first; a tie keeps the ids in order, so the list does not shuffle. */
function newestFirst(a: ConversationInfo, b: ConversationInfo): number {
  return b.updated_at - a.updated_at || a.id.localeCompare(b.id);
}

export function groupChats(list: ConversationInfo[]): FolderGroup[] {
  const byFolder = new Map<string, ConversationInfo[]>();
  for (const c of list) {
    const key = normalizeFolder(c.workspace);
    const bucket = byFolder.get(key);
    if (bucket) bucket.push(c);
    else byFolder.set(key, [c]);
  }
  const folders = [...byFolder.keys()].filter((f) => f !== '');
  const labels = folderLabels(folders);
  const groups: FolderGroup[] = [...byFolder].map(([folder, chats]) => {
    const sorted = [...chats].sort(newestFirst);
    return {
      folder,
      label: folder === '' ? NO_FOLDER : labels.get(folder) ?? folder,
      newest: sorted[0].updated_at,
      chats: sorted,
    };
  });
  return groups.sort((a, b) => b.newest - a.newest || a.folder.localeCompare(b.folder));
}

/** The chats whose title contains `query`, ignoring case. A blank query keeps them all. */
export function filterChats(list: ConversationInfo[], query: string): ConversationInfo[] {
  const q = query.trim().toLowerCase();
  if (q === '') return list;
  return list.filter((c) => c.title.toLowerCase().includes(q));
}
