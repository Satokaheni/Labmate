import { describe, expect, it } from 'vitest';
import type { ConversationInfo } from '../bindings/ConversationInfo';
import { filterChats, folderLabels, groupChats } from './order';

const chat = (id: string, workspace: string, updated_at: number, title = id): ConversationInfo => ({
  id,
  title,
  workspace,
  workspace_exists: true,
  model: 'm1',
  updated_at,
  turns: 1,
});

describe('groupChats', () => {
  it('puts each folder\'s chats newest first, by updated_at, not by arrival', () => {
    const groups = groupChats([chat('old', '/w/api', 10), chat('new', '/w/api', 30), chat('mid', '/w/api', 20)]);
    expect(groups).toHaveLength(1);
    expect(groups[0].chats.map((c) => c.id)).toEqual(['new', 'mid', 'old']);
  });

  it('orders the groups by their newest chat', () => {
    const groups = groupChats([chat('a1', '/w/alpha', 5), chat('b1', '/w/beta', 50), chat('a2', '/w/alpha', 60)]);
    expect(groups.map((g) => g.folder)).toEqual(['/w/alpha', '/w/beta']);
    expect(groups[0].newest).toBe(60);
  });

  it('a chat with no folder goes in one group labelled No folder', () => {
    const groups = groupChats([chat('x', '', 1), chat('y', '', 2)]);
    expect(groups).toHaveLength(1);
    expect(groups[0].label).toBe('No folder');
    expect(groups[0].chats).toHaveLength(2);
  });

  it('an empty list has no groups', () => {
    expect(groupChats([])).toEqual([]);
  });
});

describe('folderLabels', () => {
  it('uses the last part of the folder path', () => {
    expect(folderLabels(['/home/z/work/ab-fixtures']).get('/home/z/work/ab-fixtures')).toBe('ab-fixtures');
  });

  it('adds the parent part when two folders end the same way', () => {
    const labels = folderLabels(['/home/z/work/api', '/home/z/old/api']);
    expect(labels.get('/home/z/work/api')).toBe('work/api');
    expect(labels.get('/home/z/old/api')).toBe('old/api');
  });

  it('adds more parts until the labels differ', () => {
    const labels = folderLabels(['/a/work/api', '/b/work/api']);
    expect(labels.get('/a/work/api')).toBe('a/work/api');
    expect(labels.get('/b/work/api')).toBe('b/work/api');
  });

  it('ignores trailing slashes and backslashes', () => {
    expect(folderLabels(['/a/x/']).get('/a/x/')).toBe('x');
    expect(folderLabels(['C:\\proj\\api']).get('C:\\proj\\api')).toBe('api');
  });
});

describe('filterChats', () => {
  const list = [chat('1', '/w', 1, 'Fix average()'), chat('2', '/w', 2, 'Tests for factorial'), chat('3', '/w', 3, 'fix the LaTeX')];

  it('matches the title, ignoring case, as a substring', () => {
    expect(filterChats(list, 'FIX').map((c) => c.id)).toEqual(['1', '3']);
  });

  it('an empty or blank query keeps every chat, in the order given', () => {
    expect(filterChats(list, '   ').map((c) => c.id)).toEqual(['1', '2', '3']);
  });
});

describe('a folder label that is the root', () => {
  it('a chat in / is labelled /, not an empty name', () => {
    expect(folderLabels(['/']).get('/')).toBe('/');
  });
});

describe('a folder written with and without a trailing slash', () => {
  it('is one group, with one label', () => {
    const groups = groupChats([chat('a', '/work/api', 5), chat('b', '/work/api/', 9), chat('c', '/work/api//', 7)]);
    expect(groups).toHaveLength(1);
    expect(groups[0].label).toBe('api');
    expect(groups[0].chats).toHaveLength(3);
  });
});
