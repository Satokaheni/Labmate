// The speed meter's view half. It runs only when the replay has `meter=1` (selectApi loads it
// then), and it sends one Measurement through the engine's `record_meter` when the run is over.
// It reads the page to decide when the replayed turn starts and when its answer is complete: what
// is on screen, not the store.
import { loadFixture } from '../api/fixtures';
import type { Measurement } from '../bindings/Measurement';
import type { UiEnvelope } from '../bindings/UiEnvelope';

/** How long the meter keeps counting after the answer is complete. */
export const AFTER_COMPLETE_MS = 1000;
/** A run that has not finished by now is sent as it is: it has no answer complete, so it fails. */
export const GIVE_UP_MS = 300_000;

export interface MeterTarget {
  /** The replay's fixture: its goal and its answer are what the meter waits for. */
  fixture: string;
  /** The run's label, which the file's reader sees. */
  run: string;
  /** Sends the measurement. Called once. */
  record: (m: Measurement) => Promise<void>;
}

export interface FixtureTurn {
  goal: string;
  answer: string;
}

/** The goal and the answer of a recorded turn. */
export function fixtureTurn(events: UiEnvelope[]): FixtureTurn {
  const started = events.find((e) => e.event.type === 'turn_started');
  const ended = events.find((e) => e.event.type === 'ended');
  return {
    goal: started?.event.type === 'turn_started' ? started.event.goal : '',
    answer: ended?.event.type === 'ended' ? ended.event.answer : '',
  };
}

/** The last `n` words of an answer, without punctuation or markdown marks. */
export function lastWords(answer: string, n = 3): string {
  const words = answer
    .split(/\s+/)
    .map((w) => w.replace(/[^\p{L}\p{N}]+/gu, ''))
    .filter(Boolean);
  return words.slice(-n).join(' ');
}

const collapse = (text: string) => text.replace(/\s+/g, ' ').trim();

/** The last user message on the page, which is the live turn's once the turn has started. */
function lastUser(doc: Document): Element | null {
  const users = doc.querySelectorAll('[data-row="user"]');
  return users.length === 0 ? null : users[users.length - 1];
}

/** Whether the live turn has started: its user message is the replayed goal. */
export function turnStarted(doc: Document, goal: string): boolean {
  const user = lastUser(doc);
  return user !== null && collapse(user.textContent ?? '') === collapse(goal);
}

/**
 * Whether the live turn's answer is complete on screen: its end line is drawn, and the last words
 * of the answer are in the page. The turn is the one the last user message belongs to, so an earlier
 * turn that ends the same way does not count.
 */
export function answerDrawn(doc: Document, tail: string): boolean {
  const section = lastUser(doc)?.closest('section');
  if (!section || !section.querySelector('[data-row="end"]')) return false;
  const answer = section.querySelector('[data-row="answer"]');
  return collapse(answer?.textContent ?? '').includes(collapse(tail));
}

/**
 * Starts the meter. It records the first frame the page draws, and then the gap between frames from
 * the first frame after the replayed turn starts until a second after its answer is complete, and
 * whether the window stayed visible and focused the whole time. It sends one Measurement, once.
 */
export function startFrameMeter(target: MeterTarget): void {
  const doc = document;
  let visible = doc.visibilityState === 'visible';
  let focused = doc.hasFocus();
  let turn: FixtureTurn | null = null;
  let tail = '';
  let started = false;
  const deltas: number[] = [];
  let last = 0;
  let firstFrameAt: number | null = null;
  let completeAt: number | null = null;
  let done = false;
  let giveUp: ReturnType<typeof setTimeout> | undefined;

  const onVisibility = () => {
    if (doc.visibilityState !== 'visible') visible = false;
  };
  const onBlur = () => {
    focused = false;
  };

  const finish = () => {
    if (done) return;
    done = true;
    clearTimeout(giveUp);
    doc.removeEventListener('visibilitychange', onVisibility);
    window.removeEventListener('blur', onBlur);
    const m: Measurement = {
      run: target.run,
      frame_ms: deltas.map((d) => Math.round(d * 10) / 10),
      visible,
      focused,
      first_frame_at_ms: firstFrameAt,
      answer_complete_at_ms: completeAt,
    };
    target.record(m).catch((e: unknown) => console.error('the speed meter could not record its run:', e));
  };

  const frame = (t: number) => {
    if (done) return;
    const wall = Date.now();
    firstFrameAt ??= wall;
    visible = visible && doc.visibilityState === 'visible';
    focused = focused && doc.hasFocus();
    if (turn !== null) {
      if (!started && turnStarted(doc, turn.goal)) {
        started = true;
        last = t;
      } else if (started) {
        deltas.push(t - last);
        last = t;
        if (completeAt === null && answerDrawn(doc, tail)) completeAt = wall;
        if (completeAt !== null && wall - completeAt >= AFTER_COMPLETE_MS) return finish();
      }
    }
    requestAnimationFrame(frame);
  };

  doc.addEventListener('visibilitychange', onVisibility);
  window.addEventListener('blur', onBlur);
  giveUp = setTimeout(finish, GIVE_UP_MS);
  requestAnimationFrame(frame);
  loadFixture(target.fixture)
    .then((events) => {
      turn = fixtureTurn(events);
      tail = lastWords(turn.answer);
    })
    .catch((e: unknown) => {
      console.error('the speed meter could not read its fixture:', e);
      finish();
    });
}
