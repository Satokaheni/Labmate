// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest';
import { fixtureTurn, answerDrawn, lastWords, turnStarted } from './frameMeter';

function turnDom(goal: string, answer: string, ended: boolean): HTMLElement {
  const root = document.createElement('div');
  root.innerHTML = `
    <section>
      <div data-row="user">${goal}</div>
      <div data-row="answer">${answer}</div>
      ${ended ? '<div data-row="end">Done in 4 s</div>' : ''}
    </section>`;
  return root;
}

describe('lastWords', () => {
  it('takes the last words of the answer without punctuation or markdown', () => {
    expect(lastWords('Running `pytest` in the workspace will confirm it.\n')).toBe('will confirm it');
    expect(lastWords('done.')).toBe('done');
  });
});

describe('fixtureTurn', () => {
  it('reads the goal and the answer of the ended event', () => {
    const events = [
      { type: 'turn_started', goal: 'Fix it.', workspace: '/w', model: 'm', permission_mode: 'workspace-write' },
      { type: 'ended', status: 'done', answer: 'All good now.', elapsed_s: 1, tool_calls: 0, guard_refusals: 0, tokens: 1 },
    ].map((event) => ({ event }));
    expect(fixtureTurn(events as never)).toEqual({ goal: 'Fix it.', answer: 'All good now.' });
  });
});

describe('the page checks', () => {
  it('a turn has started when its last user message is the replayed goal', () => {
    document.body.replaceChildren(turnDom('Fix it.', '', false));
    expect(turnStarted(document, 'Fix it.')).toBe(true);
    expect(turnStarted(document, 'Something else.')).toBe(false);
  });

  it('an earlier turn with the same words does not count as the replayed one', () => {
    const root = document.createElement('div');
    root.append(turnDom('Fix it. (earlier turn 1)', 'x', true), turnDom('Other goal', '', false));
    document.body.replaceChildren(root);
    expect(turnStarted(document, 'Fix it.')).toBe(false);
  });

  it('the answer is drawn when the end line is there and the last words are on the page', () => {
    document.body.replaceChildren(turnDom('Fix it.', 'We will confirm it.', true));
    expect(answerDrawn(document, 'will confirm it')).toBe(true);
    expect(answerDrawn(document, 'something else')).toBe(false);
  });

  it('the answer is not drawn without the end line, even with its words on the page', () => {
    document.body.replaceChildren(turnDom('Fix it.', 'We will confirm it.', false));
    expect(answerDrawn(document, 'will confirm it')).toBe(false);
  });

  it('an earlier turn that ends with the same words does not finish the live one', () => {
    const root = document.createElement('div');
    root.append(turnDom('Fix it. (earlier turn 1)', 'will confirm it.', true), turnDom('Fix it.', 'Working', false));
    document.body.replaceChildren(root);
    expect(answerDrawn(document, 'will confirm it')).toBe(false);
  });
});

describe('startFrameMeter', () => {
  it('records the frames after the replayed turn starts, once, when the answer has been complete for a second', async () => {
    vi.resetModules();
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(1_000_000);
    const frames: FrameRequestCallback[] = [];
    vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => (frames.push(cb), frames.length));
    vi.spyOn(document, 'hasFocus').mockReturnValue(true);
    const recorded: unknown[] = [];
    vi.doMock('../api/fixtures', () => ({
      loadFixture: async () => [
        { event: { type: 'turn_started', goal: 'Fix it.', workspace: '/w', model: 'm', permission_mode: 'workspace-write' } },
        { event: { type: 'ended', status: 'done', answer: 'We will confirm it.', elapsed_s: 1, tool_calls: 0, guard_refusals: 0, tokens: 1 } },
      ],
    }));
    document.body.replaceChildren(document.createElement('div'));
    const { startFrameMeter } = await import('./frameMeter');
    startFrameMeter({ fixture: 'stream', run: 'stream&rate=100&history=30&meter=1', record: async (m) => void recorded.push(m) });
    await vi.waitFor(() => expect(frames.length).toBe(1));

    // A frame before the turn starts: it is the first drawn frame, but not a gap of the run.
    const runFrame = (t: number) => {
      const cb = frames.shift()!;
      cb(t);
    };
    vi.setSystemTime(1_000_000);
    runFrame(100);
    expect(frames.length).toBe(1);

    // The live turn starts: its user message is the goal.
    document.body.innerHTML = '<section><div data-row="user">Fix it.</div><div data-row="answer">Working</div></section>';
    vi.setSystemTime(1_000_100);
    runFrame(200);
    runFrame(216);
    runFrame(232);
    // The answer and its end line are drawn.
    document.body.innerHTML = '<section><div data-row="user">Fix it.</div><div data-row="answer">We will confirm it.</div><div data-row="end">Done in 1 s</div></section>';
    vi.setSystemTime(1_000_300);
    runFrame(248);
    expect(recorded).toEqual([]);
    vi.setSystemTime(1_001_300);
    runFrame(264);
    await vi.waitFor(() => expect(recorded.length).toBe(1));
    expect(recorded[0]).toEqual({
      run: 'stream&rate=100&history=30&meter=1',
      frame_ms: [16, 16, 16, 16],
      visible: true,
      focused: true,
      first_frame_at_ms: 1_000_000,
      answer_complete_at_ms: 1_000_300,
    });
    // Nothing further is sent.
    if (frames.length) runFrame(300);
    expect(recorded.length).toBe(1);
    vi.useRealTimers();
    vi.unstubAllGlobals();
    vi.doUnmock('../api/fixtures');
  });
});
