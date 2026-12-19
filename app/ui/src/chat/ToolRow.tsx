// One tool call as a line: a status dot, its label and what it touched, and the test or edit
// figures. Unfolds to the arguments and the preview when there is something to show.
import { memo, useState } from 'react';
import type { Facts } from '../bindings/Facts';
import type { CallView } from '../bindings/CallView';
import type { Step } from '../state/types';
import { formatCount, toolLabel } from './format';
import rows from './rows.module.css';
import styles from './ToolRow.module.css';

type ToolStep = Extract<Step, { kind: 'tool' }>;

/** Dot and words for a state that is not done. Anything this build does not know is shown as it is. */
interface Pending {
  dot: string;
  /** On screen, in tertiary grey, when the call never ran or left no result. */
  visible?: string;
  /** For the accessible name, in place of the dot. */
  sr: string;
}

const PENDING: Record<string, Pending> = {
  drafting: { dot: 'drafting', sr: 'writing the call' },
  waiting: { dot: 'waiting', sr: 'waiting' },
  running: { dot: 'running', sr: 'running' },
  skipped: { dot: 'skipped', visible: 'not run', sr: 'not run' },
  unfinished: { dot: 'skipped', visible: 'no result recorded', sr: 'no result recorded' },
};

function pendingOf(state: string): Pending {
  return PENDING[state] ?? { dot: 'skipped', visible: state, sr: state };
}

/** `4 passed`, or `2 of 6 failed`, from the test figures a tool reported. */
function testWords(facts: Facts): { text: string; failed: boolean } | null {
  if (facts.tests_total === null) return null;
  const failed = facts.tests_failed ?? 0;
  if (failed > 0) return { text: `${failed} of ${facts.tests_total} failed`, failed: true };
  return { text: `${facts.tests_total - failed} passed`, failed: false };
}

/** The dot and its words. A failing test run is red and says failed, even when the tool ran. */
function statusOf(step: ToolStep): Pending {
  if (step.state === 'ok') {
    const failed = (step.facts?.tests_failed ?? 0) > 0;
    return failed ? { dot: 'error', sr: 'failed' } : { dot: 'ok', sr: 'done' };
  }
  if (step.state === 'error') return { dot: 'error', sr: 'failed' };
  return pendingOf(step.state);
}

/** Arguments that say nothing (none, or an empty object) do not make a row unfoldable. */
function hasArguments(args: string): boolean {
  const t = args.trim();
  return t !== '' && t !== '{}';
}

/** The line itself: the dot, the label, what it touched, and the test or edit figures. */
function ToolWords({ step, status }: { step: ToolStep; status: Pending }) {
  const { call, facts } = step;
  const tests = facts ? testWords(facts) : null;
  // The flex gap separates the items; the accessible name of an expandable row is given whole.
  return (
    <>
      <span data-dot={status.dot} className={rows.dot} aria-hidden="true" />
      <span className={rows.label}>{toolLabel(call, step.state, facts)}</span>
      {call.detail && <Detail detail={call.detail} />}
      {isEdit(call) && (
        <span className={styles.edit}>
          <span className={styles.added}>+{call.added ?? 0}</span>{' '}
          <span className={styles.removed}>−{call.removed ?? 0}</span>
        </span>
      )}
      {tests && <span className={tests.failed ? styles.failed : undefined}>· {tests.text}</span>}
      {status.visible ? (
        <span className={rows.meta}>{status.visible}</span>
      ) : (
        <span className={rows.sr}>{status.sr}</span>
      )}
    </>
  );
}

/** An edit shows its counts unless both are zero, which says nothing. */
function isEdit(call: CallView): boolean {
  return (call.added !== null || call.removed !== null) && ((call.added ?? 0) !== 0 || (call.removed ?? 0) !== 0);
}

/** The whole row in words, for a screen reader, as a button's accessible name. */
function accessibleName(step: ToolStep, status: Pending): string {
  const { call, facts } = step;
  const tests = facts ? testWords(facts) : null;
  const detail = call.detail.trim() === '.' ? 'the workspace' : call.detail.split('\n')[0] + (call.detail.includes('\n') ? ' …' : '');
  const edit = isEdit(call) ? `+${call.added ?? 0} −${call.removed ?? 0}` : '';
  return [toolLabel(call, step.state, facts), detail, edit, tests?.text ?? '', status.visible ?? status.sr]
    .filter((part) => part !== '')
    .join(' ');
}

/** A path or command: the folder itself in words, and a command's first line with an ellipsis. */
function Detail({ detail }: { detail: string }) {
  if (detail.trim() === '.') return <span>the workspace</span>;
  const lines = detail.split('\n');
  return (
    <>
      <code className={rows.code}>{lines[0]}</code>
      {lines.length > 1 && <span> …</span>}
    </>
  );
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

function ToolRowImpl({ step }: { step: ToolStep }) {
  const [open, setOpen] = useState(false);
  const expandable = hasArguments(step.call.arguments) || (step.preview ?? '') !== '';
  const status = statusOf(step);
  return (
    <div data-row="tool" className={styles.tool}>
      {expandable ? (
        <button
          type="button"
          className={rows.button}
          aria-expanded={open}
          aria-label={accessibleName(step, status)}
          onClick={() => setOpen((o) => !o)}
        >
          <ToolWords step={step} status={status} />
        </button>
      ) : (
        <div className={rows.line}>
          <ToolWords step={step} status={status} />
        </div>
      )}
      {expandable && open && <ToolDetail step={step} />}
    </div>
  );
}

export const ToolRow = memo(ToolRowImpl);
