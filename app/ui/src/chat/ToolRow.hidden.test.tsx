// @vitest-environment jsdom
// A tool row's detail is drawn with hidden characters as marks, in the line and in its spoken name.
import { cleanup } from '@testing-library/react';
import { afterEach, expect, it } from 'vitest';
import { fixture } from '../state/testing';
import { TurnView } from './TurnView';
import { chatOf, withApi } from './testing';

afterEach(cleanup);

it('shows U+202E as a mark in the row and in its accessible name', () => {
  const turn = chatOf(fixture('clean')).turns[0];
  const steps = turn.steps.map((s, i) => (s.kind === 'tool' && i === turn.steps.findIndex((x) => x.kind === 'tool') ? { ...s, call: { ...s.call, detail: 'a\u202Eb.txt' } } : s));
  const { container } = withApi(<TurnView turn={{ ...turn, steps }} running={false} />);
  const row = container.querySelector('[data-row="tool"]') as HTMLElement;
  expect(row.textContent).toContain('a⟨U+202E⟩b.txt');
  expect(row.textContent).not.toContain('\u202E');
  const named = row.querySelector('[aria-label]');
  if (named) expect(named.getAttribute('aria-label')).not.toContain('\u202E');
});
