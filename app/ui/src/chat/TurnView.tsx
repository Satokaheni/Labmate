// One turn: the user's message, the steps in order, the answer, then how the turn ended. A turn
// that is still running shows its running line; a finished one is marked, so the view can skip
// drawing it while it is off screen.
import { memo } from 'react';
import type { Approval, Turn } from '../state/types';
import { Answer } from './Answer';
import { EndLine, NoEnd } from './EndLine';
import { RunningLine } from './RunningLine';
import { StepView } from './StepView';
import { UserBubble } from './UserBubble';
import rows from './rows.module.css';
import styles from './TurnView.module.css';

interface Props {
  turn: Turn;
  /** This is the live turn, still without its end. */
  running: boolean;
  /** The approval the run is waiting on, if any. */
  approval?: Approval;
}

/** Statuses whose end line comes before the text under it: the harness's words, or a server's. */
const END_FIRST = new Set(['blocked', 'model_error', 'cancelled', 'stopped']);
const STOPPED = new Set(['cancelled', 'stopped']);

function TurnViewImpl({ turn, running, approval }: Props) {
  const status = turn.end?.status ?? '';
  const endFirst = END_FIRST.has(status);
  const showAnswer = turn.answer !== '' && !STOPPED.has(status);

  const answer = showAnswer
    ? status === 'model_error'
      ? (
          <pre data-row="message" className={styles.message}>
            {turn.answer}
          </pre>
        )
      : (
          <div data-row="answer" className={styles.answer}>
            <Answer text={turn.answer} streaming={running} />
          </div>
        )
    : null;

  const end = turn.end ? <EndLine end={turn.end} /> : running ? null : <NoEnd />;

  return (
    <section className={styles.turn} data-finished={running ? undefined : 'true'}>
      {turn.goal && <UserBubble text={turn.goal} />}
      <div className={styles.steps}>
        {turn.steps.map((step, i) => (
          <StepView key={i} step={step} />
        ))}
      </div>
      {running && <RunningLine startedAt={turn.startedAt} answering={turn.answering} paused={approval !== undefined} />}
      {turn.incomplete && (
        <div data-row="note" className={rows.note}>
          Some of this turn couldn't be read. Reopen the chat.
        </div>
      )}
      {endFirst ? (
        <>
          {end}
          {answer}
        </>
      ) : (
        <>
          {answer}
          {end}
        </>
      )}
    </section>
  );
}

export const TurnView = memo(TurnViewImpl);
