// One step of a turn, drawn by its kind.
import type { Step } from '../state/types';
import { GuardRow } from './GuardRow';
import { TextBlock } from './TextBlock';
import { TextBoundary } from './TextBoundary';
import { ThinkRow } from './ThinkRow';
import { ToolRow } from './ToolRow';
import rows from './rows.module.css';

export function StepView({ step, waiting = false }: { step: Step; waiting?: boolean }) {
  switch (step.kind) {
    case 'think':
      return <ThinkRow text={step.text} ms={step.ms} live={step.live} />;
    case 'text':
      return (
        <TextBoundary raw={step.text} ended={!step.live}>
          <TextBlock text={step.text} live={step.live} />
        </TextBoundary>
      );
    case 'tool':
      return <ToolRow step={step} waiting={waiting} />;
    case 'guard':
      return <GuardRow step={step} />;
    case 'note':
      return (
        <div data-row="note" className={rows.note}>
          {step.text}
        </div>
      );
  }
}
