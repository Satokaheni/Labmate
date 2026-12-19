// The words and the status dot of a tool row. A row claims only what the harness reported: while a
// call runs it says what it is doing, a finished call says what it did, and the facts decide what a
// command's outcome was. Words follow the engine's tool names, so a tool the engine knows has words.
import type { CallView } from '../bindings/CallView';
import type { Facts } from '../bindings/Facts';

interface Words {
  /** The plain verb, for a call that never ran. */
  base: string;
  /** While it runs. */
  doing: string;
  /** Once it has done its work. */
  did: string;
  /** When it failed to do its work. */
  failed: string;
  /** While it waits for the user's answer. */
  wants: string;
}

const WORDS: Record<string, Words> = {
  read_file: { base: 'Read', doing: 'Reading', did: 'Read', failed: "Couldn't read", wants: 'Wants to read' },
  read_symbol: { base: 'Read', doing: 'Reading', did: 'Read', failed: "Couldn't read", wants: 'Wants to read' },
  write_file: { base: 'Write', doing: 'Writing', did: 'Wrote', failed: "Couldn't write", wants: 'Wants to write' },
  edit_file: { base: 'Edit', doing: 'Editing', did: 'Edited', failed: "Couldn't edit", wants: 'Wants to edit' },
  list_dir: { base: 'List', doing: 'Listing', did: 'Listed', failed: "Couldn't list", wants: 'Wants to list' },
  grep: { base: 'Search', doing: 'Searching', did: 'Searched', failed: "Couldn't search", wants: 'Wants to search' },
  glob: { base: 'Search', doing: 'Searching', did: 'Searched', failed: "Couldn't search", wants: 'Wants to search' },
  find_symbol: { base: 'Search', doing: 'Searching', did: 'Searched', failed: "Couldn't search", wants: 'Wants to search' },
  web_search: {
    base: 'Search the web',
    doing: 'Searching the web',
    did: 'Searched the web',
    failed: "Couldn't search the web",
    wants: 'Wants to search the web',
  },
  web_fetch: { base: 'Fetch', doing: 'Fetching', did: 'Fetched', failed: "Couldn't fetch", wants: 'Wants to fetch' },
  // Commands keep their done words (`Ran`, `Ran tests`): they can run and still fail, and their facts say how.
  shell: { base: 'Run', doing: 'Running', did: 'Ran', failed: 'Ran', wants: 'Wants to run' },
  run_tests: { base: 'Run tests', doing: 'Running tests', did: 'Ran tests', failed: 'Ran tests', wants: 'Wants to run tests' },
};

const COMMANDS = new Set(['shell', 'run_tests']);

/**
 * A command the harness reported nothing about never ran: its facts are null. A test run is the same
 * when it gives no exit code and no figures, and was not stopped by the clock.
 */
export function neverRan(call: CallView, facts: Facts | null | undefined): boolean {
  if (!COMMANDS.has(call.name)) return false;
  if (!facts) return true;
  return call.name === 'run_tests' && facts.exit_code === null && facts.tests_total === null && !facts.timed_out;
}

/** Null facts on a call the engine calls ok are not taken as never ran: only an error with no facts is. */
function neverRanCall(call: CallView, facts: Facts | null | undefined, state: string): boolean {
  return neverRan(call, facts) && (facts != null || state === 'error');
}

/** The row's label for a call in a state. A tool with no words of its own keeps its name. */
export function toolLabel(call: CallView, state: string, facts: Facts | null | undefined): string {
  const words = WORDS[call.name];
  if (!words) return call.label;
  if (state === 'running' || state === 'drafting' || state === 'waiting') return words.doing;
  if (state === 'skipped' || state === 'unfinished') return words.base;
  if (COMMANDS.has(call.name) && neverRanCall(call, facts, state)) return "Didn't run";
  if (state === 'error') return COMMANDS.has(call.name) ? words.did : words.failed;
  return words.did;
}

/** What a waiting call wants, in the words of its tool. */
export function wantsLabel(call: CallView): string {
  const words = WORDS[call.name];
  return words ? words.wants : `Wants to use ${call.name}`;
}

/** The status of a row: its dot, its label, the words after it, and the words shown in place of a status. */
export interface Outcome {
  dot: string;
  label: string;
  /** After the label, in red when `failed`. */
  tail?: string;
  failed?: boolean;
  /** Shown in tertiary grey in place of a status: the call never ran, or left no result. */
  visible?: string;
  /** For a screen reader, in place of the dot. */
  sr: string;
}

/** `4 passed`, or `2 of 6 failed`, from the test figures a tool reported. */
export function testWords(facts: Facts): { text: string; failed: boolean } | null {
  if (facts.tests_total === null) return null;
  const failed = facts.tests_failed ?? 0;
  if (failed > 0) return { text: `${failed} of ${facts.tests_total} failed`, failed: true };
  return { text: `${facts.tests_total - failed} passed`, failed: false };
}

/** A command's outcome, from the facts the harness gave, whatever state the engine reported. */
function commandOutcome(label: string, facts: Facts): Outcome {
  const counts = testWords(facts);
  const fail = (tail: string): Outcome => ({ dot: 'error', label, tail: `· ${tail}`, failed: true, sr: 'failed' });
  if (facts.timed_out) return fail('timed out');
  // No exit code and not timed out: the run was stopped. Never green, whatever figures it had.
  if (facts.exit_code === null) return fail(counts ? `${counts.text} · stopped` : 'stopped');
  if (counts?.failed) return fail(counts.text);
  if (facts.exit_code === 0) {
    if (facts.tests_total === 0) return { dot: 'skipped', label, tail: '· no tests found', sr: 'done' };
    return { dot: 'ok', label, tail: counts ? `· ${counts.text}` : undefined, sr: 'done' };
  }
  if (facts.tests_total === 0) return fail(`no tests ran · exit ${facts.exit_code}`);
  return fail(`exit ${facts.exit_code}`);
}

/** The dot and words of a row: the call's state as the engine reported it, and its facts. */
export function toolOutcome(call: CallView, state: string, facts: Facts | null | undefined, waiting = false): Outcome {
  if (waiting) return { dot: 'waiting', label: wantsLabel(call), sr: 'waiting for your answer' };
  const label = toolLabel(call, state, facts);
  const words = WORDS[call.name];
  if (state === 'running' || state === 'drafting' || state === 'waiting') {
    return { dot: state === 'drafting' ? 'drafting' : state === 'waiting' ? 'waiting' : 'running', label, sr: state === 'drafting' ? 'writing the call' : state };
  }
  if (state === 'skipped') return { dot: 'skipped', label, visible: 'not run', sr: 'not run' };
  if (state === 'unfinished') return { dot: 'skipped', label, visible: 'no result recorded', sr: 'no result recorded' };
  if (state !== 'ok' && state !== 'error') return { dot: 'skipped', label, visible: state, sr: state };
  if (words && COMMANDS.has(call.name) && neverRanCall(call, facts, state)) return { dot: 'error', label, failed: true, sr: 'failed' };
  if (words && COMMANDS.has(call.name) && facts) return commandOutcome(label, facts);
  if (state === 'error') return { dot: 'error', label, failed: true, sr: 'failed' };
  const counts = facts ? testWords(facts) : null;
  if (counts?.failed) return { dot: 'error', label, tail: `· ${counts.text}`, failed: true, sr: 'failed' };
  return { dot: 'ok', label, tail: counts ? `· ${counts.text}` : undefined, sr: 'done' };
}
