// The rules that keep a live run and a reopened chat the same, checked over every recorded run.
import { describe, expect, it } from 'vitest';
import type { UiEnvelope } from '../bindings/UiEnvelope';
import { apply } from './reducer';
import { emptyChat, type Chat } from './types';
import { FIXTURE_NAMES, fixture, randomBatches, seeded, storedOnly } from './testing';

// `saved` is known only to a live run (run_closed is never stored), so it is left out.
// The approval card is part of what a reopened chat shows.
function shown(chat: Chat) {
  return {
    turns: chat.turns.map(({ saved: _saved, ...turn }) => turn),
    approval: chat.approval,
  };
}

const start = (events: UiEnvelope[]) => emptyChat(events[0].conversation);
const running = (events: UiEnvelope[]): Chat => ({ ...start(events), running: true });

describe.each(FIXTURE_NAMES)('recorded run %s', (name) => {
  const full = fixture(name);

  it('live_equals_reopened: the full run and only its stored events show the same chat', () => {
    const live = apply(running(full), full);
    const reopened = apply(running(full), storedOnly(full));
    expect(shown(live)).toEqual(shown(reopened));
  });

  it('after_every_stored_event_live_and_reopened_show_the_same_chat', () => {
    // The end state alone can hide a streamed step that a later stored event happens to clear.
    // So this checks each stored boundary: a reply must leave only what the store holds.
    full.forEach((_, i) => {
      if (full[i].seq === null) return;
      const upTo = full.slice(0, i + 1);
      const live = apply(running(full), upTo);
      const reopened = apply(running(full), storedOnly(upTo));
      expect(shown(live), `after event ${i} (${full[i].event.type})`).toEqual(shown(reopened));
    });
  });

  it('batching_does_not_matter: one event at a time gives the same chat as all at once', () => {
    const all = apply(running(full), full);
    const oneByOne = full.reduce((chat, e) => apply(chat, [e]), running(full));
    expect(oneByOne).toEqual(all);
  });

  it('any split into batches gives the same chat', () => {
    const all = apply(running(full), full);
    for (let seed = 1; seed <= 25; seed++) {
      const batches = randomBatches(full, seeded(seed));
      const split = batches.reduce((chat, batch) => apply(chat, batch), running(full));
      expect(split, `seed ${seed}`).toEqual(all);
    }
  });

  it('a_turn_replayed_twice_is_the_same', () => {
    const once = apply(running(full), full);
    const twice = apply(once, full);
    expect(twice).toEqual(once);
  });
});

it('every recorded run is in the list the tests cover', () => {
  expect(FIXTURE_NAMES).toEqual(['approval', 'blocked', 'clean', 'failed-tool', 'guard', 'model_error', 'stream']);
});
