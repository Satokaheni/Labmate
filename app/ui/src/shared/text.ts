// Small text helpers the chat column, the box and the sidebar all need.
import type { ReactNode } from 'react';

/** The first line of a message, trimmed: a queue row, a kept chat's title. */
export function firstLine(text: string): string {
  return text.split('\n')[0].trim();
}

/** The text of React children, when they are only text and numbers. */
export function textOf(n: ReactNode): string {
  if (typeof n === 'string' || typeof n === 'number') return String(n);
  if (Array.isArray(n)) return n.map(textOf).join('');
  return '';
}
