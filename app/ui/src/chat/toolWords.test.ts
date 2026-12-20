// The words and the dot of a tool row: what a call is doing, what it did, and what the facts say
// about a command's outcome. A row only claims what the harness reported.
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import type { CallView } from '../bindings/CallView';
import type { Facts } from '../bindings/Facts';
import { toolLabel, toolOutcome, wantsLabel } from './toolWords';

const none: Facts = { exit_code: null, timed_out: false, tests_total: null, tests_failed: null, results: null };
const call = (name: string, label: string, detail = ''): CallView => ({
  id: 'c1',
  name,
  label,
  detail,
  added: null,
  removed: null,
  arguments: '{}',
});
const shell = call('shell', 'Ran', 'cargo test');
const tests = call('run_tests', 'Ran tests', 'calc');

describe('toolLabel', () => {
  it('says what a running call is doing, never what it did', () => {
    expect(toolLabel(call('read_file', 'Read'), 'running', none)).toBe('Reading');
    expect(toolLabel(call('edit_file', 'Edited'), 'drafting', none)).toBe('Editing');
    expect(toolLabel(call('write_file', 'Wrote'), 'waiting', none)).toBe('Writing');
    expect(toolLabel(call('list_dir', 'Listed'), 'running', none)).toBe('Listing');
    expect(toolLabel(call('web_search', 'Searched the web'), 'running', none)).toBe('Searching the web');
    expect(toolLabel(call('web_fetch', 'Fetched'), 'running', none)).toBe('Fetching');
  });

  it('says a search or a symbol read in the present tense while it runs', () => {
    expect(toolLabel(call('grep', 'Searched', 'TODO'), 'running', none)).toBe('Searching');
    expect(toolLabel(call('glob', 'Searched', '*.rs'), 'drafting', none)).toBe('Searching');
    expect(toolLabel(call('find_symbol', 'Searched', 'mean'), 'waiting', none)).toBe('Searching');
    expect(toolLabel(call('read_symbol', 'Read', 'mean'), 'running', none)).toBe('Reading');
  });

  it('says what a finished call did, and what a failed one could not do', () => {
    expect(toolLabel(call('grep', 'Searched', 'TODO'), 'ok', none)).toBe('Searched');
    expect(toolLabel(call('grep', 'Searched', 'TODO'), 'error', none)).toBe("Couldn't search");
    expect(toolLabel(call('read_symbol', 'Read', 'mean'), 'error', none)).toBe("Couldn't read");
    expect(toolLabel(call('read_file', 'Read'), 'error', none)).toBe("Couldn't read");
    expect(toolLabel(call('edit_file', 'Edited'), 'error', none)).toBe("Couldn't edit");
  });

  it('keeps the shell and test labels as they are when done', () => {
    expect(toolLabel(shell, 'running', none)).toBe('Running');
    expect(toolLabel(tests, 'running', none)).toBe('Running tests');
    expect(toolLabel(shell, 'ok', none)).toBe('Ran');
    // Empty facts mean the run was cut off, not that it never ran: only null facts say that (R63).
    expect(toolLabel(tests, 'ok', none)).toBe('Ran tests');
    expect(toolLabel(tests, 'error', none)).toBe('Ran tests');
  });

  it('gives a call that never ran or left no result its plain verb', () => {
    expect(toolLabel(call('read_file', 'Read', 'a.py'), 'skipped', none)).toBe('Read');
    expect(toolLabel(call('edit_file', 'Edited', 'a.py'), 'unfinished', none)).toBe('Edit');
    expect(toolLabel(shell, 'skipped', none)).toBe('Run');
    expect(toolLabel(tests, 'unfinished', none)).toBe('Run tests');
  });

  it('keeps a tool with no verbs of its own under its name in every state', () => {
    expect(toolLabel(call('code_semantic_search', 'Searched code'), 'running', none)).toBe('Searched code');
    expect(toolLabel(call('code_semantic_search', 'Searched code'), 'error', none)).toBe('Searched code');
  });

  it('gives every tool the engine can report words of its own, not its past label', () => {
    const source = readFileSync(fileURLToPath(new URL('../../../src-tauri/src/ui_event/tools.rs', import.meta.url)), 'utf8');
    const names = new Set<string>();
    for (const arm of source.matchAll(/((?:"[a-z_]+"\s*\|?\s*)+)=>/g)) {
      for (const name of arm[1].matchAll(/"([a-z_]+)"/g)) names.add(name[1]);
    }
    names.delete('finish');
    expect(names.size).toBeGreaterThan(5);
    for (const name of names) {
      expect(toolLabel(call(name, 'PAST'), 'running', none), name).not.toBe('PAST');
    }
  });
});

describe('toolOutcome', () => {
  const facts = (f: Partial<Facts>): Facts => ({ ...none, ...f });

  it('a command that exits 0 is green and says Ran', () => {
    expect(toolOutcome(shell, 'ok', facts({ exit_code: 0 }))).toMatchObject({ dot: 'ok', label: 'Ran', tail: undefined });
  });

  it('a test run that passed says how many passed, green', () => {
    expect(toolOutcome(tests, 'ok', facts({ exit_code: 0, tests_total: 6, tests_failed: 0 }))).toMatchObject({
      dot: 'ok',
      label: 'Ran tests',
      tail: '· 6 passed',
    });
  });

  it('a command that exits non-zero is red, with its exit code, though the engine reported ok', () => {
    expect(toolOutcome(shell, 'ok', facts({ exit_code: 101 }))).toMatchObject({ dot: 'error', label: 'Ran', tail: '· exit 101' });
  });

  it('a failing test run says how many failed, red, rather than its exit code', () => {
    expect(toolOutcome(tests, 'ok', facts({ exit_code: 101, tests_total: 6, tests_failed: 2 }))).toMatchObject({
      dot: 'error',
      tail: '· 2 of 6 failed',
    });
  });

  it('tests that did not compile say no tests ran, not 0 passed', () => {
    expect(toolOutcome(tests, 'ok', facts({ exit_code: 101, tests_total: 0, tests_failed: 0 }))).toMatchObject({
      dot: 'error',
      tail: '· no tests ran · exit 101',
    });
  });

  it('a command that timed out is red and says so', () => {
    expect(toolOutcome(shell, 'error', facts({ timed_out: true, exit_code: null }))).toMatchObject({ dot: 'error', tail: '· timed out' });
  });

  it('a command with facts but no exit code and no timeout says it stopped', () => {
    expect(toolOutcome(shell, 'error', facts({}))).toMatchObject({ dot: 'error', label: 'Ran', tail: '· stopped' });
  });

  it("a refused command with no facts says Didn't run, red", () => {
    expect(toolOutcome(shell, 'error', null)).toMatchObject({ dot: 'error', label: "Didn't run" });
  });

  it('a running command is a spinner with the running words', () => {
    expect(toolOutcome(shell, 'running', null)).toMatchObject({ dot: 'running', label: 'Running' });
  });

  it('a call that never ran says not run, with its plain verb', () => {
    expect(toolOutcome(shell, 'skipped', null)).toMatchObject({ dot: 'skipped', label: 'Run', visible: 'not run' });
  });

  it('a call with no result says so, with its plain verb', () => {
    expect(toolOutcome(call('edit_file', 'Edited', 'a.py'), 'unfinished', null)).toMatchObject({
      dot: 'skipped',
      label: 'Edit',
      visible: 'no result recorded',
    });
  });

  it('a state this build does not know is shown as it is', () => {
    expect(toolOutcome(shell, 'paused', null)).toMatchObject({ dot: 'skipped', visible: 'paused' });
  });

  it('a call waiting for approval is the waiting dot and says what it wants', () => {
    expect(toolOutcome(shell, 'running', null, true)).toMatchObject({ dot: 'waiting', label: 'Wants to run' });
  });
});

describe('wantsLabel', () => {
  it('says what a waiting call wants, by its tool', () => {
    expect(wantsLabel(call('shell', 'Ran'))).toBe('Wants to run');
    expect(wantsLabel(call('run_tests', 'Ran tests'))).toBe('Wants to run tests');
    expect(wantsLabel(call('edit_file', 'Edited'))).toBe('Wants to edit');
    expect(wantsLabel(call('write_file', 'Wrote'))).toBe('Wants to write');
    expect(wantsLabel(call('web_fetch', 'Fetched'))).toBe('Wants to fetch');
    expect(wantsLabel(call('grep', 'Searched'))).toBe('Wants to search');
  });

  it('says Wants to use and the name for a tool with no verbs', () => {
    expect(wantsLabel(call('code_semantic_search', 'Searched code'))).toBe('Wants to use code_semantic_search');
  });
});
