// A seeded random session against the store, with a small engine that keeps the pump's rules.
// Each session types, sends, queues, switches chats, opens and answers, while the engine delivers
// its events in pieces and fails some starts and loads. At the end nothing typed may be lost or
// doubled, and no run or queue may be stranded. A failure prints the seed and the steps it took.
import { expect, it } from 'vitest';
import { createStore } from './store';
import { apply } from './reducer';
import { emptyChat } from './types';
import { seeded } from './testing';

const started = (goal = 'Hi') => ({ type: 'turn_started', goal, workspace: '/w', model: 'm', permission_mode: 'workspace-write' });
const ended = (status: string, answer = '') => ({ type: 'ended', status, answer, elapsed_s: 1, tool_calls: 0, guard_refusals: 0, tokens: 0 });
const reply = (x: any = {}) => ({ type: 'model_reply', summary: false, text: '', reasoning: null, calls: [], answer: null, elapsed_ms: 10, prompt_tokens: 1, completion_tokens: 1, reasoning_tokens: 0, ...x });
const call = (id: string, name = 'shell') => ({ id, name, label: name, detail: '', added: null, removed: null, arguments: '{}' });

// A small engine that keeps the pump's rules: stored events have a seq, a run's slot is freed before
// its close is delivered, an attach replays the turn's stored events and drops deltas until the next model call.
const micro = async () => { for (let i = 0; i < 12; i++) await Promise.resolve(); };
export async function trial(seed: number, o: any): Promise<{ bad: string[]; log: string[] }> {
  const log: string[] = [];
  const rnd = seeded(seed); const pick = (n: number) => Math.floor(rnd() * n); const frames: any[] = []; const ops: Array<() => void> = []; const convs: any = {}; const accepted: string[] = []; let ids = 0, texts = 0; const typedAll: string[] = []; const lostWhy: string[] = [];
  for (const id of ['old1', 'old2']) convs[id] = { id, stored: [], run: null, turns: 0 };
  const sinkPush = (sink: any, e: any) => { if (e.event.type === 'model_call') sink.gap = false; if (e.event.type.endsWith('_delta') && sink.gap) return; sink.q.push(e); };
  const begin = (c: any, goal: string, on: any) => {
    c.turns++; const S = `${c.id}-s${c.turns}`; const base = { conversation: c.id, session: S, turn: c.turns, at: 1 }; let seq = 0; const st = (event: any) => ({ ...base, seq: ++seq, event }); const lv = (event: any) => ({ ...base, seq: null, event });
    const status = ['done', 'done', 'cancelled', 'blocked'][pick(4)]; const script: any[] = [st({ type: 'model_call', summary: false }), lv({ type: 'text_delta', text: 'Look' }), lv({ type: 'text_delta', text: 'ing' }), st(reply({ text: 'Looking', calls: [call('a'), call('b')] })), st({ type: 'tool_started', id: 'a', call: call('a') })];
    const ask = rnd() < 0.4; if (ask) script.push(st({ type: 'approval_asked', call_id: 'a', tool: 'shell', command: `cmd ${S}`, folder: '/w', covers: null }), 'gate', st({ type: 'approval_answered', call_id: 'a', answer: 'allow_once', waited_ms: 1 }));
    script.push(st({ type: 'tool_done', id: 'a', ok: true, duration_ms: 1, preview: '', chars: 0, cut: false, facts: {} })); if (status === 'done') script.push(st({ type: 'model_call', summary: false }), lv({ type: 'answer_delta', text: 'do' }), st(reply({ calls: [call('f', 'finish')], answer: 'done' }))); if (status === 'cancelled') script.push(st({ type: 'cancelled' })); script.push(st(ended(status, status === 'done' ? 'done' : 'x')));
    const sink: any = { q: [], on, gap: false }; c.run = { script, sinks: [sink], gate: false, first: { ...base, seq: 0 }, base }; const ts = { ...base, seq: 1, event: started(goal) }; script.forEach((e) => { if (e !== 'gate' && e.seq) e.seq++; }); c.stored.push(ts); sinkPush(sink, ts); return { conversation: c.id, session: S, turn: c.turns };
  };
  const api: any = {
    bootstrap: async () => ({ settings: { workspace: '/w', model: 'm' }, config: { state: 'missing' }, conversations: [], running: [], mac: false, replay: null }), listConversations: async () => [],
    sendMessage: (a: any, on: any) => new Promise((res, rej) => { let c = a.conversation ? convs[a.conversation] : null; if (c?.run) { ops.push(() => rej('busy')); bad.push(`sent while running: ${a.goal}`); return; } if (rnd() < o.fail) { ops.push(() => rej('setup')); return; } if (!c) { const id = `new${++ids}`; c = convs[id] = { id, stored: [], run: null, turns: 0 }; } accepted.push(a.goal); const r = begin(c, a.goal, on); ops.push(() => res(r)); }),
    openConversation: (id: string) => new Promise((res, rej) => { const c = convs[id]; const fail = rnd() < o.loadFail; ops.push(() => (fail ? rej('store busy') : res({ info: {}, events: c.stored.slice(), blocked_reason: null }))); }),
    attachRun: async (id: string, on: any) => { const c = convs[id]; if (!c.run) throw "This chat isn't running."; const sink: any = { q: [], on, gap: true }; c.stored.filter((e: any) => e.session === c.run.base.session).forEach((e: any) => sink.q.push(e)); c.run.sinks.push(sink); },
    answerApproval: async (id: string, _callId: string, command: string) => { const c = convs[id]; if (!c.run?.gate) throw 'No question'; if (command !== `cmd ${c.run.base.session}`) bad.push('wrong command answered'); c.run.gate = false; }, stopRun: async () => true, renameConversation: async () => {}, deleteConversation: async (id: string) => { convs[id].deleted = true; },
  };
  const bad: string[] = []; const s = createStore(api, { schedule: (f) => { frames.push(f); } }); await s.start(); const late: any[] = [];
  const engine = () => { const runs = Object.values(convs).filter((c: any) => c.run && !c.run.gate) as any[]; if (!runs.length) return; const c = runs[pick(runs.length)]; const e = c.run.script.shift(); if (e === 'gate') { c.run.gate = true; return; } if (e) { if (e.seq) c.stored.push(e); c.run.sinks.forEach((k: any) => sinkPush(k, e)); } if (!c.run.script.length) { const r = c.run; c.run = null; r.sinks.forEach((k: any) => { k.q.push({ ...r.base, seq: null, event: { type: 'run_closed', saved: true } }); late.push(k); }); } };
  const sinks = () => [...late, ...Object.values(convs).flatMap((c: any) => c.run?.sinks ?? [])].filter((k: any) => k.q.length); const deliver = () => { const k = sinks(); if (!k.length) return; const x = k[pick(k.length)]; x.on(x.q.splice(0, 1 + pick(5))); };
  const cur = (): any => { const st = s.getState(); return st.open.kind === 'chat' ? st.chats[st.open.id] ?? { draft: '', running: false } : st.fresh[st.open.token]; };
  const type = () => { const t = `<m${++texts}>`; typedAll.push(t); s.setDraft(cur().draft ? `${cur().draft} ${t}` : t); };
  const submit = () => { const c = cur(); if (!c.draft) return; if (s.getState().open.kind === 'chat' && c.running) s.queueText(c.draft); else { if (s.getState().open.kind === 'fresh' && c.pending !== null && !o.secondSend) return; const d = c.draft; s.setDraft(''); void s.send(d); } };
  // Deletes a chat that is not running and has nothing typed in it (a delete discards what is in the chat).
  const deleteOne = () => { const ids = Object.keys(s.getState().chats).filter((id) => convs[id] && !convs[id].deleted && !convs[id].run && !s.getState().chats[id].draft && !s.getState().chats[id].queue.length && s.getState().chats[id].pending === null && !s.getState().chats[id].running); if (ids.length) s.remove(ids[pick(ids.length)]).catch(() => undefined); };
  const user = [deleteOne, type, type, submit, submit, submit, () => s.openChat(['old1', 'old2', ...Object.keys(s.getState().chats)][pick(2 + Object.keys(s.getState().chats).length)]), () => s.newChat(['/a', '/b'][pick(2)]), () => { const k = Object.keys(s.getState().fresh); if (k.length) s.openFresh(Number(k[pick(k.length)])); }, () => { const c = cur(); if (c.approval) void s.answer(c.approval.callId, 'allow_once'); }];
  const op = () => { if (ops.length) ops.splice(pick(ops.length), 1)[0](); };
  for (let i = 0; i < 160; i++) { const r = rnd(); if (r < 0.3) { const k = pick(user.length); log.push(`user${k}`); user[k](); } else if (r < 0.55) { log.push('engine'); engine(); } else if (r < 0.75) { log.push('deliver'); deliver(); } else if (r < 0.88) { log.push('frame'); frames.splice(0).forEach((f) => f()); } else { log.push('op'); op(); } await micro(); }
  for (let i = 0; i < 4000; i++) { log.push('drain'); const st = s.getState(); for (const c of Object.values(st.chats) as any[]) if (c.approval && convs[c.id]?.run?.gate) { s.openChat(c.id); void s.answer(c.approval.callId, 'allow_once'); } while (ops.length) op(); engine(); while (sinks().length) deliver(); frames.splice(0).forEach((f) => f()); await micro(); if (o.loadFail && i === 50) { o = { ...o, loadFail: 0 }; Object.keys(st.chats).forEach((id) => s.openChat(id)); } if (i > 120 && !ops.length && !frames.length && !sinks().length && !Object.values(convs).some((c: any) => c.run && !c.run.gate)) break; }
  const st = s.getState(); for (const c of Object.values(convs) as any[]) { const v: any = st.chats[c.id]; if (c.deleted) { if (v) bad.push(`deleted chat came back ${c.id}`); continue; } if (c.run) bad.push(`stranded ${c.id}: gate=${c.run.gate} running=${v?.running} card=${!!v?.approval}`); if (!v) { if (c.stored.length) bad.push(`no chat ${c.id}`); continue; } if (v.running && !c.run) bad.push(`stuck running ${c.id}`); if (v.queue.length) bad.push(`queue left ${c.id}`); const strip = (x: any) => JSON.stringify(x.turns.map(({ saved: _s, ...t }: any) => t)); if (c.stored.length && !c.run && (v.turns.length || !o.loadFail0) && strip(v) !== strip(apply({ ...emptyChat(c.id), running: true }, c.stored))) bad.push(`differs ${c.id}`); }
  const held = JSON.stringify([Object.values(st.chats).map((c: any) => [c.draft, c.queue, c.pending]), Object.values(st.fresh).map((f: any) => [f.draft, f.pending, f.queue])]); for (const t of typedAll) { const a = accepted.filter((g) => g.includes(t)).length; const h = held.split(t).length - 1; if (a + h === 0) bad.push(`LOST ${t}`); if (a > 1) bad.push(`SENT ${a}x ${t}`); if (a + h > 1 && a < 2) bad.push(`TWICE ${t} sent=${a} held=${h}`); } void lostWhy; return { bad, log };
}
const SEEDS = 100;
const CONFIGS: Record<string, any> = {
  'no failures': { fail: 0, loadFail: 0 },
  'failed starts': { fail: 0.35, loadFail: 0 },
  'failed starts, second sends': { fail: 0.35, loadFail: 0, secondSend: true },
  'failed loads too': { fail: 0.2, loadFail: 0.3, secondSend: true },
};

it('random sessions lose no typed text, strand no run and no queue, and send nothing twice', async () => {
  const failures: string[] = [];
  let sessions = 0;
  for (const [name, o] of Object.entries(CONFIGS)) {
    for (let seed = 1; seed <= SEEDS; seed++) {
      sessions++;
      const { bad, log } = await trial(seed, { ...o });
      if (bad.length) failures.push(`[${name}] seed ${seed}: ${bad.slice(0, 4).join('; ')}\n  steps: ${log.join(' ')}`);
    }
  }
  if (failures.length) throw new Error(`${failures.length} of ${sessions} sessions failed. First:\n${failures.slice(0, 3).join('\n\n')}`);
  expect(sessions).toBe(SEEDS * Object.keys(CONFIGS).length);
});
