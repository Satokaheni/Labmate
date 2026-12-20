// The approval card replaces the box while a risky command waits for an answer. Nothing has focus
// when it appears, and its buttons ignore clicks for the first 300 ms, so a click meant for
// something else cannot approve a command. After a click all three are off until the answer is
// recorded. What is shown is drawn with hidden characters as marks; the answer still carries the
// original command.
import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import type { AnswerChoice } from '../bindings/AnswerChoice';
import type { Approval } from '../state/types';
import { coversText, toolTitle } from './labels';
import { visibleText } from '../shared/visibleText';
import styles from './notices.module.css';

/** Clicks in this window after the card appears are ignored. */
export const GUARD_MS = 300;
/** More lines than this are cut, with half a line showing, and the box says how many there are. */

interface ApprovalCardProps {
  approval: Approval;
  onAnswer: (answer: AnswerChoice) => Promise<boolean>;
  onStop: () => void;
}

export function ApprovalCard({ approval, onAnswer, onStop }: ApprovalCardProps) {
  const [shownAt] = useState(() => Date.now());
  const [busy, setBusy] = useState(false);
  const command = visibleText(approval.command);
  const folder = visibleText(approval.folder);
  const scope = visibleText(coversText(approval.tool, approval.covers));
  const hidden = command.changed || folder.changed || scope.changed;
  const lines = approval.command.split('\n').length;
  // The note shows whenever the box really scrolls, so a cut is never mistaken for the whole command.
  const commandRef = useRef<HTMLPreElement>(null);
  const [scrolls, setScrolls] = useState(false);
  const measure = () => {
    const el = commandRef.current;
    setScrolls(el !== null && el.scrollHeight > el.clientHeight + 1);
  };
  // Measured after every render, and again on the next frame, since the layout can settle after mount.
  useLayoutEffect(measure);
  useEffect(() => {
    const frame = requestAnimationFrame(measure);
    // The sidebar can be dragged, which changes the card's width without changing the window's.
    const observer = typeof ResizeObserver === 'function' && commandRef.current ? new ResizeObserver(measure) : undefined;
    if (observer && commandRef.current) observer.observe(commandRef.current);
    window.addEventListener('resize', measure);
    return () => {
      cancelAnimationFrame(frame);
      window.removeEventListener('resize', measure);
      observer?.disconnect();
    };
  });
  const scrollNote = lines > 1 ? `${lines} lines, scroll to read them all` : 'Scroll to read it all';

  const answer = async (choice: AnswerChoice) => {
    if (busy || Date.now() - shownAt < GUARD_MS) return;
    setBusy(true);
    // The buttons stay off while the answer is on its way. They come back only when it was not taken.
    let taken = false;
    try {
      taken = await onAnswer(choice);
    } finally {
      if (!taken) setBusy(false);
    }
  };

  return (
    <div role="alertdialog" aria-labelledby="approval-title" aria-describedby="approval-command" className={styles.approval}>
      <p id="approval-title" className={styles.approvalTitle}>
        Waiting for your approval
      </p>
      <p className={styles.kind}>{toolTitle(approval.tool)}</p>
      <pre ref={commandRef} id="approval-command" data-testid="command" className={styles.command}>
        {command.text}
      </pre>
      {scrolls && <p className={styles.hint}>{scrollNote}</p>}
      <p className={styles.folderLine}>
        in <bdi className={styles.isolated}>{folder.text}</bdi>
      </p>
      {hidden && <p className={styles.warnLine}>This command has hidden characters.</p>}
      <div className={styles.answers}>
        <button
          type="button"
          className={styles.stop}
          onClick={(e) => {
            // The card's own guard, and no second click of a double click.
            if (e.detail > 1 || Date.now() - shownAt < GUARD_MS) return;
            onStop();
          }}
        >
          Stop the run
        </button>
        <button type="button" className={styles.button} disabled={busy} onClick={() => answer('reject')}>
          Reject
        </button>
        <button type="button" className={styles.buttonPrimary} disabled={busy} onClick={() => answer('allow_once')}>
          Allow once
        </button>
        <button type="button" className={styles.button} disabled={busy} onClick={() => answer('always_allow')}>
          <span>Always allow</span>
          <span className={styles.scope}>
            <bdi className={styles.isolated}>{scope.text}</bdi>
          </span>
        </button>
      </div>
    </div>
  );
}
