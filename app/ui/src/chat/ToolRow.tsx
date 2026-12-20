// One tool call as a line: a status dot, its label and what it touched, and the test or edit
// figures. Unfolds to the arguments and the preview when there is something to show.
import { memo, useState } from 'react';
import type { CallView } from '../bindings/CallView';
import type { Step } from '../state/types';
import { formatCount } from './format';
import { testWords, toolOutcome, type Outcome } from './toolWords';
import { visibleText } from '../shared/visibleText';
import rows from './rows.module.css';
import styles from './ToolRow.module.css';

type ToolStep = Extract<Step, { kind: 'tool' }>;

/** Arguments that say nothing (none, or an empty object) do not make a row unfoldable. */
function hasArguments(args: string): boolean {
  const t = args.trim();
  return t !== '' && t !== '{}';
}

/** An edit shows its counts unless both are zero, which says nothing. */
function isEdit(call: CallView): boolean {
  return (call.added !== null || call.removed !== null) && ((call.added ?? 0) !== 0 || (call.removed ?? 0) !== 0);
}

/** Edit counts say what the call will do or did, so they show unless it never ran or failed. */
function showsCounts(step: ToolStep, waiting: boolean): boolean {
  if (!isEdit(step.call)) return false;
  return waiting || step.state === 'ok' || step.state === 'running';
}

/** The line itself: the dot, the label, what it touched, and the test or edit figures. */
function ToolWords({ step, outcome, counts }: { step: ToolStep; outcome: Outcome; counts: boolean }) {
  const { call } = step;
  // The flex gap separates the items; the accessible name of an expandable row is given whole.
  return (
    <>
      <span data-dot={outcome.dot} className={rows.dot} aria-hidden="true" />
      <span className={rows.label}>{outcome.label}</span>
      {call.detail && <Detail detail={call.detail} />}
      {counts && (
        <span className={styles.edit}>
          <span className={styles.added}>+{call.added ?? 0}</span>{' '}
          <span className={styles.removed}>−{call.removed ?? 0}</span>
        </span>
      )}
      {outcome.tail && <span className={outcome.failed ? styles.failed : undefined}>{outcome.tail}</span>}
      {outcome.visible ? (
        <span className={rows.meta}>{outcome.visible}</span>
      ) : (
        <span className={rows.sr}>{outcome.sr}</span>
      )}
    </>
  );
}

/** The whole row in words, for a screen reader, as a button's accessible name. */
function accessibleName(step: ToolStep, outcome: Outcome, counts: boolean): string {
  const { call, facts } = step;
  const tests = facts ? testWords(facts) : null;
  const detail = call.detail.trim() === '.' ? 'the workspace' : visibleText(call.detail).text;
  const edit = counts ? `+${call.added ?? 0} −${call.removed ?? 0}` : '';
  return [outcome.label, detail, edit, outcome.tail ?? (tests?.text ?? ''), outcome.visible ?? outcome.sr]
    .filter((part) => part !== '')
    .join(' ');
}

/** A path or command as the engine gives it: the folder itself in words. */
function Detail({ detail }: { detail: string }) {
  if (detail.trim() === '.') return <span>the workspace</span>;
  return <code className={rows.code}>{visibleText(detail).text}</code>;
}

/** What a row unfolds to: the arguments, the preview, and whether the preview was cut. */
function ToolDetail({ step }: { step: ToolStep }) {
  const { call, chars, cut } = step;
  const text = step.preview ?? '';
  return (
    <div className={styles.detail}>
      {hasArguments(call.arguments) && <pre className={styles.block}>{call.arguments}</pre>}
      {text !== '' && <pre className={styles.block}>{text}</pre>}
      {cut && (
        <div className={styles.cut}>
          Cut: showing {formatCount(text.length)} of {formatCount(chars ?? 0)} characters
        </div>
      )}
    </div>
  );
}

function ToolRowImpl({ step, waiting = false }: { step: ToolStep; waiting?: boolean }) {
  const [open, setOpen] = useState(false);
  const expandable = hasArguments(step.call.arguments) || (step.preview ?? '') !== '';
  const outcome = toolOutcome(step.call, step.state, step.facts, waiting);
  const counts = showsCounts(step, waiting);
  return (
    <div data-row="tool" className={styles.tool}>
      {expandable ? (
        <button
          type="button"
          className={rows.button}
          aria-expanded={open}
          aria-label={accessibleName(step, outcome, counts)}
          onClick={() => setOpen((o) => !o)}
        >
          <ToolWords step={step} outcome={outcome} counts={counts} />
        </button>
      ) : (
        <div className={rows.line}>
          <ToolWords step={step} outcome={outcome} counts={counts} />
        </div>
      )}
      {expandable && open && <ToolDetail step={step} />}
    </div>
  );
}

export const ToolRow = memo(ToolRowImpl);
