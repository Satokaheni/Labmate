// The approval card replaces the box while a risky command waits for an answer. Nothing has focus
// when it appears, and its buttons ignore clicks for the first 300 ms, so a click meant for
// something else cannot approve a command. After an answer, all three are off until it is recorded.
import { useState } from 'react';
import type { AnswerChoice } from '../bindings/AnswerChoice';
import type { Approval } from '../state/types';
import { coversText } from './labels';
import styles from './notices.module.css';

/** Clicks in this window after the card appears are ignored. */
export const GUARD_MS = 300;

interface ApprovalCardProps {
  approval: Approval;
  onAnswer: (answer: AnswerChoice) => Promise<void>;
  onStop: () => void;
}

export function ApprovalCard({ approval, onAnswer, onStop }: ApprovalCardProps) {
  const [shownAt] = useState(() => Date.now());
  const [busy, setBusy] = useState(false);
  const titleId = 'approval-title';
  const commandId = 'approval-command';

  const answer = async (choice: AnswerChoice) => {
    if (busy || Date.now() - shownAt < GUARD_MS) return;
    setBusy(true);
    try {
      await onAnswer(choice);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div role="alertdialog" aria-labelledby={titleId} aria-describedby={commandId} className={styles.approval}>
      <p id={titleId} className={styles.approvalTitle}>
        Waiting for your approval
      </p>
      <pre id={commandId} data-testid="command" className={styles.command}>
        {approval.command}
      </pre>
      <p className={styles.folderLine}>in {approval.folder}</p>
      <div className={styles.answers}>
        <button type="button" className={styles.button} disabled={busy} onClick={() => answer('reject')}>
          Reject
        </button>
        <button type="button" className={styles.button} disabled={busy} onClick={() => answer('allow_once')}>
          Allow once
        </button>
        <button type="button" className={styles.buttonPrimary} disabled={busy} onClick={() => answer('always_allow')}>
          <span>Always allow</span>
          <span className={styles.scope}>{coversText(approval.tool, approval.covers)}</span>
        </button>
      </div>
      <button type="button" className={styles.stop} onClick={onStop}>
        Stop the run
      </button>
    </div>
  );
}
