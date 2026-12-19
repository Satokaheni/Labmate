import { describe, expect, it } from 'vitest';
import { afterRunClosed } from './queue';

describe('afterRunClosed', () => {
  it('a turn that ended done sends the first queued message and keeps the rest', () => {
    expect(afterRunClosed({ queue: ['a', 'b'], draft: 'typing' }, 'done')).toEqual({
      queue: ['b'],
      draft: 'typing',
      send: 'a',
    });
  });

  it('the queue moves on one message at a time, each after a done turn', () => {
    let state = { queue: ['a', 'b', 'c'], draft: '' };
    const sent: string[] = [];
    for (let turn = 0; turn < 3; turn++) {
      const step = afterRunClosed(state, 'done');
      if (step.send !== null) sent.push(step.send);
      state = { queue: step.queue, draft: step.draft };
    }
    expect(sent).toEqual(['a', 'b', 'c']);
    expect(state.queue).toEqual([]);
  });

  it.each([
    ['blocked', 'blocked'],
    ['cancelled', 'cancelled'],
    ['model_error', 'model_error'],
    ['no end recorded', undefined],
  ])('a turn that ended %s puts the queue above the draft and sends nothing', (_, status) => {
    expect(afterRunClosed({ queue: ['a', 'b'], draft: 'typing' }, status)).toEqual({
      queue: [],
      draft: 'a\n\nb\n\ntyping',
      send: null,
    });
  });

  it('with an empty draft the queue becomes the draft alone', () => {
    expect(afterRunClosed({ queue: ['a', 'b'], draft: '' }, 'cancelled')).toEqual({
      queue: [],
      draft: 'a\n\nb',
      send: null,
    });
  });

  it('with an empty queue nothing changes and nothing is sent', () => {
    expect(afterRunClosed({ queue: [], draft: 'typing' }, 'done')).toEqual({
      queue: [],
      draft: 'typing',
      send: null,
    });
  });
});
