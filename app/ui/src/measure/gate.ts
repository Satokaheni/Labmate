// The speed gate's numbers, from one run's frame times. Pure: no DOM, no clock.

/** The gate's limits. A run passes when every one holds. */
export const GATE = { p95Max: 20, longestMax: 100, over50Max: 3 } as const;

export interface GateInput {
  /** The gap between each frame and the one before, in ms, from the first frame after the turn started. */
  frameMs: number[];
  /** Whether the window was visible for the whole run. */
  visible: boolean;
  /** Whether the window was focused for the whole run. */
  focused: boolean;
  /** Whether the answer was drawn in full by the end of the run. */
  answerComplete: boolean;
}

export interface GateResult {
  frames: number;
  p50: number;
  p95: number;
  p99: number;
  longest: number;
  over50: number;
  over100: number;
  pass: boolean;
  /** Why the run failed, in words; empty when it passed. */
  reason: string;
}

/** Nearest-rank percentile of an ascending-sorted list; 0 for an empty one. */
function rank(sorted: number[], p: number): number {
  if (sorted.length === 0) return 0;
  const i = Math.min(sorted.length, Math.max(1, Math.ceil((p / 100) * sorted.length)));
  return sorted[i - 1];
}

export function gateVerdict(input: GateInput): GateResult {
  const sorted = [...input.frameMs].sort((a, b) => a - b);
  const p95 = rank(sorted, 95);
  const longest = sorted.length === 0 ? 0 : sorted[sorted.length - 1];
  const over50 = sorted.filter((d) => d > 50).length;
  const reasons: string[] = [];
  if (sorted.length === 0) reasons.push('no frames were measured');
  if (!input.visible) reasons.push('the window was not visible for the whole run');
  if (!input.focused) reasons.push('the window was not focused for the whole run');
  if (!input.answerComplete) reasons.push('the answer was not complete on screen');
  if (sorted.length > 0 && p95 > GATE.p95Max) reasons.push(`p95 ${p95} ms is over ${GATE.p95Max} ms`);
  if (longest > GATE.longestMax) reasons.push(`longest frame ${longest} ms is over ${GATE.longestMax} ms`);
  if (over50 > GATE.over50Max) reasons.push(`${over50} frames over 50 ms is more than ${GATE.over50Max}`);
  return {
    frames: sorted.length,
    p50: rank(sorted, 50),
    p95,
    p99: rank(sorted, 99),
    longest,
    over50,
    over100: sorted.filter((d) => d > GATE.longestMax).length,
    pass: reasons.length === 0,
    reason: reasons.join('; '),
  };
}
