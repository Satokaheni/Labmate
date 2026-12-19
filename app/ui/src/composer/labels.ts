// The words the input box shows: pill labels, the approval scope, and the meters. Plain functions
// so the wording can be tested exactly.
import type { StartArgs } from '../bindings/StartArgs';

const MODE_LABELS: Record<StartArgs['mode'], string> = {
  'read-only': 'Read only',
  'workspace-write': 'Workspace write',
  'full-access': 'Full access',
};

export function modeLabel(mode: StartArgs['mode']): string {
  return MODE_LABELS[mode];
}

/** The model's name, with the thinking budget after it when one is chosen. */
export function modelPillText(model: string, budget: number | null, canSetBudget: boolean): string {
  return canSetBudget && budget !== null ? `${model} · think ${budget}` : model;
}

/**
 * What "Always allow" covers, in the words the card uses. A shell command covers its first words;
 * any other tool covers every call of that tool; no cover means this exact command only.
 */
export function coversText(tool: string, covers: string | null): string {
  if (covers === null) return 'this exact command in this chat';
  if (tool !== 'shell') return `every ${covers} call in this chat`;
  const words = covers.split(/\s+/).filter(Boolean);
  if (words.length <= 1) return `any ${words[0] ?? covers} command in this chat`;
  return `any ${words.slice(0, -1).join(', ')} or ${words[words.length - 1]} command in this chat`;
}

export function tokensPerSecond(rate: number): string {
  return `${Math.round(rate)} tok/s`;
}

/** The context fill: prompt tokens over the model's window. Null when the window is unknown. */
export function contextMeter(promptTokens: number, window: number): { text: string; percent: number } | null {
  if (window <= 0) return null;
  const percent = Math.round((promptTokens / window) * 100);
  return { text: `context ${percent}% of ${Math.round(window / 1000)}k`, percent };
}

/** The first line of a message, trimmed, for the queue's rows. */
export function firstLine(text: string): string {
  return text.split('\n')[0].trim();
}
