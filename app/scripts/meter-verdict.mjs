// Prints one measurement file's gate verdict, from the same gate.ts the meter uses, so the script
// and the view can never disagree on a limit. Run with: node --experimental-strip-types meter-verdict.mjs <file>
import { readFileSync } from 'node:fs';
import { gateVerdict } from '../ui/src/measure/gate.ts';

const m = JSON.parse(readFileSync(process.argv[2], 'utf8'));
const v = gateVerdict({
  frameMs: m.frame_ms,
  visible: m.visible,
  focused: m.focused,
  answerComplete: m.answer_complete_at_ms !== null,
});
const since = (at) => (at === null || m.process_started_ms === null ? 'n/a' : Math.round(at - m.process_started_ms));
const parts = [
  `frames=${v.frames}`,
  `p50=${v.p50}`,
  `p95=${v.p95}`,
  `p99=${v.p99}`,
  `longest=${v.longest}`,
  `over50=${v.over50}`,
  `over100=${v.over100}`,
  `visible=${m.visible ? 1 : 0}`,
  `focused=${m.focused ? 1 : 0}`,
  `complete=${m.answer_complete_at_ms !== null ? 1 : 0}`,
  `pass=${v.pass ? 'PASS' : 'FAIL'}`,
  `launch_ms=${since(m.first_frame_at_ms)}`,
  `shell_ms=${since(m.env_fixed_ms)}`,
];
console.log(parts.join(' ') + (v.reason ? ` reason="${v.reason}"` : ''));
