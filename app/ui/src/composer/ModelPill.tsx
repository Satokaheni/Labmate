// The model pill: the model in use with its thinking budget, opening a menu of the models (each
// with a dot for whether it answers) and the thinking choices when the model sets its budget.
import { useRef, useState } from 'react';
import type { ModelInfo } from '../bindings/ModelInfo';
import { modelPillText } from './labels';
import type { Check } from './modelChecks';
import { Menu } from '../shared/Menu';
import menu from '../shared/menu.module.css';
import styles from './composer.module.css';

interface ModelPillProps {
  models: ModelInfo[];
  current: string;
  budget: number | null;
  canSetBudget: boolean;
  running: boolean;
  checks: Record<string, Check>;
  onOpen: () => void;
  onChoose: (name: string) => void;
  onBudget: (budget: number | null) => void;
  /** After a choice, the box takes focus back. */
  onDone?: () => void;
}

const BUDGETS: Array<{ label: string; value: number | null }> = [
  { label: '0', value: 0 },
  { label: '128', value: 128 },
  { label: '512', value: 512 },
  { label: 'Default', value: null },
];

function dotState(check: Check | undefined): 'ok' | 'no' | 'idle' {
  if (check?.status !== 'done') return 'idle';
  return check.answers ? 'ok' : 'no';
}

function detailOf(check: Check | undefined): string {
  if (!check) return 'Not checked yet';
  return check.status === 'checking' ? 'Checking…' : check.detail;
}

export function ModelPill({ models, current, budget, canSetBudget, running, checks, onOpen, onChoose, onBudget, onDone }: ModelPillProps) {
  const [open, setOpen] = useState(false);
  const anchor = useRef<HTMLButtonElement>(null);
  const label = current === '' ? 'No model' : modelPillText(current, budget, canSetBudget);

  const toggle = () => {
    if (open) {
      setOpen(false);
      return;
    }
    setOpen(true);
    onOpen();
  };

  return (
    <>
      <button ref={anchor} type="button" className={styles.pill} aria-label={label} aria-haspopup="menu" aria-expanded={open} onClick={toggle}>
        {label} <span aria-hidden="true">▾</span>
      </button>
      {open && (
        <Menu anchor={anchor.current} label="Model" onClose={() => setOpen(false)} returnFocus={onDone}>
          {models.map((m) => {
            const check = checks[m.name];
            return (
              <button
                key={m.name}
                type="button"
                role="menuitemradio"
                aria-checked={m.name === current}
                className={menu.item}
                onClick={() => {
                  setOpen(false);
                  onChoose(m.name);
                  onDone?.();
                }}
              >
                <span className={styles.dot} data-dot={dotState(check)} aria-hidden="true" />
                <span className={menu.itemText}>
                  <span>{m.name}</span>
                  <span className={menu.detail}>{detailOf(check)}</span>
                </span>
              </button>
            );
          })}
          {running && <p className={menu.note}>Applies to your next message</p>}
          {canSetBudget && (
            <div role="group" aria-label="Thinking" className={menu.group}>
              <span className={menu.groupLabel}>Thinking</span>
              {BUDGETS.map((b) => (
                <button
                  key={b.label}
                  type="button"
                  role="menuitemradio"
                  aria-checked={budget === b.value}
                  className={menu.item}
                  onClick={() => {
                    setOpen(false);
                    onBudget(b.value);
                    onDone?.();
                  }}
                >
                  {b.label}
                </button>
              ))}
            </div>
          )}
        </Menu>
      )}
    </>
  );
}
