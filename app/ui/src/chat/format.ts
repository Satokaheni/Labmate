// Words and numbers as the chat shows them. Plain English, in the forms the brief fixes.
/** Most of a reasoning excerpt, in characters, before it is cut at a word. */
const EXCERPT_CHARS = 120;

/**
 * One line of reasoning: the beginning of finished reasoning, or the end of live reasoning. Backticks
 * and line breaks are left out, and a cut falls between words.
 */
export function thinkExcerpt(text: string, live: boolean): string {
  // Only the part that can show is cleaned: a long reasoning is not scanned on every frame.
  const part = live ? text.slice(-EXCERPT_CHARS * 4) : text.slice(0, EXCERPT_CHARS * 4);
  const flat = part.replace(/`/g, '').replace(/\s+/g, ' ').trim();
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

/** Seconds as `41s`, minutes as `2m 5s`, an hour or more as `1h 5m`; under a second as `<1s`. */
export function formatSeconds(seconds: number): string {
  if (seconds < 1) return '<1s';
  const total = Math.round(seconds);
  if (total < 60) return `${total}s`;
  if (total < 3600) return `${Math.floor(total / 60)}m ${total % 60}s`;
  return `${Math.floor(total / 3600)}h ${Math.floor((total % 3600) / 60)}m`;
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
  // A read-only refusal is about the mode, not about an edit: `permission` denies every non-read.
  if (guard === 'permission' && action === 'deny') return 'Not allowed in read-only mode';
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
