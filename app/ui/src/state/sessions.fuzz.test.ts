// Random sessions against the store (the engine and the user are in sessions.engine.ts). Each kind of
// session turns on one family of moves. At the end nothing typed may be lost or doubled, no run or queue
// may be stranded, and what is shown must equal what a reopen would show. A failure prints the seed and
// the kind; `FUZZ_KIND=<name> FUZZ_SEED=<n>` runs that one session again, with its steps.
import { expect, it } from 'vitest';
import { trial } from './sessions.engine';

const all = { fail: 0.2, loadFail: 0.3, secondSend: true, boot: true, incView: 0.25, incLive: 0.05, del: true, delFail: 0.3, stop: true };
const KINDS: Record<string, object> = {
  plain: { fail: 0, loadFail: 0 },
  'failed starts, second sends': { fail: 0.35, secondSend: true },
  'failed loads': { fail: 0.2, loadFail: 0.3, secondSend: true },
  'runs live at the start': { boot: true },
  'runs live at the start, failed loads': { boot: true, loadFail: 0.3 },
  deletes: { del: true, delFail: 0.3, fail: 0.2, loadFail: 0.3, secondSend: true },
  stop: { stop: true, fail: 0.2, secondSend: true },
  'unreadable turns': { incView: 0.25, incLive: 0.05 },
  'runs live at the start, unreadable turns': { boot: true, incView: 0.25, incLive: 0.05 },
  everything: all,
  'late start answers': { lateStart: true, del: true, incView: 0.25, incLive: 0.05 },
  'composer writes the draft first': { keepDraft: true },
  'box that sends to the chat it was pressed in': { box: true, secondSend: true },
  'box, folder chosen with text in it, failures': { box: true, folder: true, fail: 0.3, loadFail: 0.2, secondSend: true },
  'box, everything': { ...all, box: true, folder: true },
  'composer writes the draft first, failures': { keepDraft: true, fail: 0.35, loadFail: 0.3, secondSend: true },
};
const PER_KIND = Number(process.env.FUZZ_PER_KIND ?? 120);

it('random sessions lose no typed text, strand no run, and send nothing twice', async () => {
  const only = process.env.FUZZ_KIND;
  const one = process.env.FUZZ_SEED ? [Number(process.env.FUZZ_SEED)] : null;
  const seeds = one ?? Array.from({ length: PER_KIND }, (_, i) => i + 1);
  const failures: string[] = [];
  const perKind: string[] = [];
  let sessions = 0;
  for (const [name, o] of Object.entries(KINDS)) {
    if (only && only !== name) continue;
    let badCount = 0;
    for (const seed of seeds) {
      sessions++;
      const { bad, log } = await trial(seed, { ...o }, one !== null);
      if (bad.length) badCount++;
      if (bad.length) failures.push(`[${name}] seed ${seed}: ${bad.slice(0, 4).join('; ')}${one ? `\n${log.join('\n')}` : ''}`);
    }
    if (badCount) perKind.push(`${name}: ${badCount}`);
  }
  if (failures.length) throw new Error(`${failures.length} of ${sessions} sessions failed (${perKind.join(', ')}). First:\n${failures.slice(0, 5).join('\n')}`);
  expect(sessions).toBeGreaterThan(0);
}, 600000);
