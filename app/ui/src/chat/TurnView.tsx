// One turn: the user's message, the steps in order, the answer, then how the turn ended. A turn
// that is still running shows its running line.
import { memo } from 'react';
import { isStopped } from '../shared/statuses';
import type { Approval, Turn } from '../state/types';
import { Answer } from './Answer';
import { EndLine, NoEnd } from './EndLine';
import { TextBoundary } from './TextBoundary';
import { RunningLine } from './RunningLine';
import { StepView } from './StepView';
import { UnsavedTurn } from './UnsavedTurn';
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

/** A call that has a result, of any kind, is no longer waiting for an answer. */
function hasResult(state: string): boolean {
  return ['ok', 'error', 'skipped', 'unfinished'].includes(state);
}

function TurnViewImpl({ turn, running, approval }: Props) {
  const status = turn.end?.status ?? '';
  const endFirst = END_FIRST.has(status);
  const showAnswer = turn.answer !== '' && !isStopped(status);

  const answer = showAnswer
    ? status === 'model_error'
      ? (
          <pre data-row="message" className={styles.message}>
            {turn.answer}
          </pre>
        )
      : (
          <div data-row="answer" className={styles.answer}>
            <TextBoundary raw={turn.answer} ended={!running}>
              <Answer text={turn.answer} streaming={running} />
            </TextBoundary>
          </div>
        )
    : null;

  const end = turn.end ? <EndLine end={turn.end} /> : running ? null : <NoEnd />;
  const unsaved = !running && turn.saved === false ? <UnsavedTurn listed={turn.unsavedBy === 'list'} /> : null;

  return (
    <section className={styles.turn}>
      {turn.goal && <UserBubble text={turn.goal} />}
      <div className={styles.steps}>
        {turn.steps.map((step, i) => (
          <StepView key={i} step={step} waiting={step.kind === 'tool' && step.id === approval?.callId && !hasResult(step.state)} />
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
          {unsaved}
          {answer}
        </>
      ) : (
        <>
          {answer}
          {end}
          {unsaved}
        </>
      )}
    </section>
  );
}

export const TurnView = memo(TurnViewImpl);
