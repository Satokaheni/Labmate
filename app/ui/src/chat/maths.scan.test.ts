// Marks that never close must not make the parser slow: once one scan finds no closing mark in a
// paragraph, later ones give up at once. Judged by growth (2,000 marks against 500 in the same run),
// not by a time.
import remarkGfm from 'remark-gfm';
import remarkMath from 'remark-math';
import remarkParse from 'remark-parse';
import { unified } from 'unified';
import { describe, expect, it } from 'vitest';
import { mathRules } from './remarkMaths';

const parser = unified().use(remarkParse).use(remarkGfm).use(remarkMath, { singleDollarTextMath: false }).use(mathRules).freeze();

function cpu(p: typeof parser, md: string): number {
  const start = process.cpuUsage();
  p.parse(md);
  const used = process.cpuUsage(start);
  return (used.user + used.system) / 1000;
}

/** The fastest of five runs, so one busy moment does not decide. */
const best = (p: typeof parser, md: string) => Math.min(...[1, 2, 3, 4, 5].map(() => cpu(p, md)));

const CASES: [string, (n: number) => string][] = [
  ['\\( with no close, in one paragraph', (n) => '\\(a '.repeat(n)],
  ['\\[ with no close, in one paragraph', (n) => `x ${'\\[a '.repeat(n)}`],
  ['\\[ x on every line', (n) => '\\[ x\n'.repeat(n)],
  ['\\( x on every line', (n) => '\\( x\n'.repeat(n)],
  ['- \\[ x on every line', (n) => '- \\[ x\n'.repeat(n)],
];

describe('marks that never close', () => {
  for (const [name, make] of CASES) {
    it(`${name}: four times the marks take about four times as long, not sixteen`, { timeout: 120000 }, () => {
      best(parser, make(300)); // warm up
      const small = Math.max(best(parser, make(500)), 5);
      const large = best(parser, make(2000));
      expect(large / small, `500: ${small} ms, 2,000: ${large} ms`).toBeLessThan(9);
    });
  }
});
