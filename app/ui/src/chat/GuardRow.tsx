// A guard that stopped or changed something in the run: what it did in words, its message in an
// amber note, and the refused draft folded under it.
import { memo, useState } from 'react';
import type { Step } from '../state/types';
import { visibleText } from '../shared/visibleText';
import { guardWords } from './format';
import rows from './rows.module.css';
import styles from './GuardRow.module.css';

type GuardStep = Extract<Step, { kind: 'guard' }>;

/** A short lead ending in a colon, such as `Not yet:`, that the message opens with. */
const LEAD = /^([A-Z][\w ]{0,28}:)\s+/;

function splitLead(message: string): { lead: string; rest: string } {
  const m = LEAD.exec(message);
  return m ? { lead: m[1], rest: message.slice(m[0].length) } : { lead: '', rest: message };
}

function GuardRowImpl({ step }: { step: GuardStep }) {
  const [open, setOpen] = useState(false);
  const { lead, rest } = splitLead(visibleText(step.message).text);
  return (
    <div data-row="guard" className={styles.guard}>
      <div className={rows.line}>
        <span data-dot="guard" className={rows.dot} aria-hidden="true" />
        <span className={styles.words}>{guardWords(step.guard, step.action)}</span>
      </div>
      <div data-row="guard-note" className={styles.note}>
        {lead && (
          <>
            <strong className={styles.lead}>{lead}</strong>{' '}
          </>
        )}
        {rest}
      </div>
      {step.draft !== undefined && (
        <div className={styles.draft}>
          <button type="button" className={styles.toggle} aria-expanded={open} onClick={() => setOpen((o) => !o)}>
            Draft answer
          </button>
          {open && <div className={styles.text}>{step.draft}</div>}
        </div>
      )}
    </div>
  );
}

export const GuardRow = memo(GuardRowImpl);
