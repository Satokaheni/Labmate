// @vitest-environment jsdom
// A command's row from the facts the engine really sends: null when the harness reported nothing, which
// means the call never ran; a null exit code when it was stopped; the test figures a run gave.
import { cleanup } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import type { Facts } from '../bindings/Facts';
import { TurnView } from './TurnView';
import { chatOf, envelopes, turnStarted, withApi } from './testing';

afterEach(cleanup);

function rowOf(name: string, facts: Facts | null, ok: boolean, detail = 'cargo test -p calc') {
  const chat = chatOf(
    envelopes([
      turnStarted(),
      { type: 'tool_started', id: 'c1', call: { id: 'c1', name, label: name === 'shell' ? 'Ran' : 'Ran tests', detail, added: null, removed: null, arguments: '{}' } },
      // The engine sends null when the harness reported nothing; the bindings still say Facts until its change lands.
      { type: 'tool_done', id: 'c1', ok, duration_ms: 0, preview: '', chars: 0, cut: false, facts: facts as unknown as Facts },
    ]),
  );
  const turn = chat.turns[chat.turns.length - 1];
  const { container } = withApi(<TurnView turn={turn} running={false} />);
  const row = container.querySelector('[data-row="tool"]') as HTMLElement;
  return { row, text: row.textContent ?? '', dot: row.querySelector('[data-dot]')?.getAttribute('data-dot') };
}

const NONE: Facts = { exit_code: null, timed_out: false, tests_total: null, tests_failed: null, results: null };

describe('a command the harness reported nothing about never ran', () => {
  it('a rejected call (facts null) says Didn\'t run, in red', () => {
    const r = rowOf('shell', null, false, 'rm -rf build');
    expect(r.dot).toBe('error');
    expect(r.text).toContain("Didn't run");
    expect(r.text).not.toContain('Ran');
  });

  it('a cancelled call (facts null) says Didn\'t run, in red', () => {
    const r = rowOf('run_tests', null, false);
    expect(r.dot).toBe('error');
    expect(r.text).toContain("Didn't run");
  });

  it('test figures with no exit code and no count: a run that never ran says Didn\'t run', () => {
    const r = rowOf('run_tests', NONE, false);
    expect(r.dot).toBe('error');
    expect(r.text).toContain("Didn't run");
  });
});

describe('a command stopped part way is red, never green', () => {
  it('shell stopped by the deadline, no exit code: red, · stopped', () => {
    const r = rowOf('shell', NONE, false);
    expect(r.dot).toBe('error');
    expect(r.text).toContain('Ran');
    expect(r.text).toContain('· stopped');
  });

  it('tests stopped after 4 passed: red, 4 passed in front of · stopped', () => {
    const r = rowOf('run_tests', { ...NONE, tests_total: 4, tests_failed: 0 }, false);
    expect(r.dot).toBe('error');
    expect(r.text).toContain('· 4 passed · stopped');
  });

  it('tests stopped before any result, 0 counted: red, never 0 passed in green', () => {
    const r = rowOf('run_tests', { ...NONE, tests_total: 0, tests_failed: 0 }, false);
    expect(r.dot).toBe('error');
    expect(r.text).toContain('· 0 passed · stopped');
  });
});

describe('an exit 0 run that found no tests', () => {
  it('is grey, and says no tests found, not 0 passed', () => {
    const r = rowOf('run_tests', { ...NONE, exit_code: 0, tests_total: 0, tests_failed: 0 }, true);
    expect(r.dot).toBe('skipped');
    expect(r.text).toContain('· no tests found');
    expect(r.text).not.toContain('0 passed');
  });
});
