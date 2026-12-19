// Words and numbers as the chat shows them. Plain English, in the forms the brief fixes.
import type { CallView } from '../bindings/CallView';
import type { Facts } from '../bindings/Facts';

/** What a tool with its own verbs says while it runs, and once it has done, or failed to do, its work. */
interface Verbs {
  doing: string;
  did: string;
  failed: string;
}

const VERBS: Record<string, Verbs> = {
  read_file: { doing: 'Reading', did: 'Read', failed: "Couldn't read" },
  write_file: { doing: 'Writing', did: 'Wrote', failed: "Couldn't write" },
  edit_file: { doing: 'Editing', did: 'Edited', failed: "Couldn't edit" },
  list_dir: { doing: 'Listing', did: 'Listed', failed: "Couldn't list" },
  web_search: { doing: 'Searching the web', did: 'Searched the web', failed: "Couldn't search the web" },
  web_fetch: { doing: 'Fetching', did: 'Fetched', failed: "Couldn't fetch" },
};

/** Commands keep the server's own done label (`Ran`, `Ran tests`): they can run and still fail. */
const RUNNERS: Record<string, { doing: string }> = {
  shell: { doing: 'Running' },
  run_tests: { doing: 'Running tests' },
};

/**
 * The words for a tool row. A row only claims what has happened: while a call runs it says what it
 * is doing, and a failure says what did not happen. A tool with no verbs of its own keeps its label.
 */
export function toolLabel(call: CallView, state: string, facts: Facts | null | undefined): string {
  const verbs = VERBS[call.name];
  const runner = RUNNERS[call.name];
  if (!verbs && !runner) return call.label;
  if (state === 'ok') return verbs ? verbs.did : call.label;
  if (state === 'error') {
    if (verbs) return verbs.failed;
    if (facts && facts.tests_total !== null) return call.label;
    if (facts && facts.exit_code !== null) return `${call.label} · exit ${facts.exit_code}`;
    return "Didn't run";
  }
  return verbs ? verbs.doing : runner.doing;
}

/** Most of a reasoning excerpt, in characters, before it is cut at a word. */
const EXCERPT_CHARS = 120;

/**
 * One line of reasoning: the beginning of finished reasoning, or the end of live reasoning. Backticks
 * and line breaks are left out, and a cut falls between words.
 */
export function thinkExcerpt(text: string, live: boolean): string {
  const flat = text.replace(/`/g, '').replace(/\s+/g, ' ').trim();
  if (flat.length <= EXCERPT_CHARS) return flat;
  if (live) {
    const tail = flat.slice(-EXCERPT_CHARS);
    const space = tail.indexOf(' ');
    return space >= 0 ? tail.slice(space + 1) : tail;
  }
  const head = flat.slice(0, EXCERPT_CHARS);
  const space = head.lastIndexOf(' ');
  return space > 0 ? head.slice(0, space) : head;
}

/** Seconds as `41s`, minutes as `2m 5s`; under a second as `<1s`. */
export function formatSeconds(seconds: number): string {
  if (seconds < 1) return '<1s';
  const total = Math.round(seconds);
  if (total < 60) return `${total}s`;
  return `${Math.floor(total / 60)}m ${total % 60}s`;
}

/** Tokens as `18.2k` from a thousand up; smaller counts as they are. */
export function formatTokens(tokens: number): string {
  return tokens < 1000 ? `${tokens}` : `${(tokens / 1000).toFixed(1)}k`;
}

/** A count with thousands separators: `4,000`. */
export function formatCount(n: number): string {
  return n.toLocaleString('en-US');
}

export function toolCount(n: number): string {
  return `${n} tool call${n === 1 ? '' : 's'}`;
}

export function guardRefusalCount(n: number): string {
  return `${n} guard refusal${n === 1 ? '' : 's'}`;
}

/** What a guard did, in words. The guard's message is shown under it, not here. */
export function guardWords(guard: string, action: string): string {
  switch (action) {
    case 'refuse':
    case 'block':
      return `Finish sent back by the ${guard} guard`;
    case 'deny':
      return `Edit refused by the ${guard} guard`;
    case 'nudge':
      return 'Repeated calls noticed';
    case 'stop':
      return 'Stopped for repeating the same call';
    default:
      return `${guard} guard: ${action}`;
  }
}

/** The head of an end line: how the turn ended. */
export function endHead(status: string): string {
  switch (status) {
    case 'done':
      return 'Done';
    case 'blocked':
      return 'Blocked';
    case 'model_error':
      return 'Model error';
    case 'cancelled':
    case 'stopped':
      return 'Stopped';
    default:
      return status.charAt(0).toUpperCase() + status.slice(1);
  }
}
