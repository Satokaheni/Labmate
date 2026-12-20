// A seeded engine and a random user for the store, with every move that has stranded or doubled text:
// runs live at the start, attaches answered late and refused, turns the store can't read (in a view, and
// at the end of a live run), deletes that fail or are refused, Stop, a reload, a folder chosen with text
// in the box, and an input box that writes its draft on every change and keeps typing while the model is
// checked. The engine keeps the pump's rules: stored events carry a seq, a run's slot is freed before its
// close is delivered, an attach replays the turn's stored events and then drops deltas until the next
// model call.
import { runDefaults } from './helpers';
import { createWorld, MODELS, type Chosen } from './sessions.fake';
import { judge } from './sessions.judge';
import { micro, type Kind } from './sessions.world';
import { createStore } from './store';
import type { Chat } from './types';

export async function trial(seed: number, kind: Kind, trace = false): Promise<{ bad: string[]; log: string[] }> {
  const world = createWorld(seed, kind, trace);
  const { o, pick, ops, convs, accepted, bad, log, L, begin, api, running, engine, sinks, deliver, rnd, chosen } = world;
  const frames: Array<() => void> = [];
  const typedAll: string[] = [];
  const discarded = new Set<string>();
  let texts = 0;

  if (o.boot) {
    begin(convs.old1, 'earlier', []);
    if (rnd() < 0.5) begin(convs.old2, 'earlier', []);
  }
  const s = createStore(api, { schedule: (f) => void frames.push(f) });
  const starting = s.start();
  if (!o.boot) await starting;
  else await micro();

  // What the user does.
  type Current = { draft: string; pending: string | null; running?: boolean; approval?: Chat['approval'] };
  const cur = (): Current => {
    const st = s.getState();
    if (st.open.kind === 'fresh') return st.fresh[st.open.token];
    return st.chats[st.open.id] ?? { draft: '', pending: null, running: false };
  };
  /** Set between pressing Send and the send that follows: the box can't send again. */
  let pressed = false;
  const type = () => {
    const t = `<m${++texts}>`;
    typedAll.push(t);
    const c = cur();
    s.setDraft(c.draft ? `${c.draft} ${t}` : t);
    L(`  typed ${t} in ${JSON.stringify(s.getState().open)}`);
  };
  /**
   * What a message pressed now must run with, worked out from the saved settings the way the engine
   * reads them (a model the config doesn't define is the default; a budget only for a model that takes one).
   */
  // The choice itself, as the user made it: not what the engine has saved so far.
  let mine: { model: string | null; turn_budget: number | null; mode: string | null } = { model: 'm', turn_budget: null, mode: null };
  const settingsNow = (): Chosen => {
    const saved = mine;
    const known = MODELS.find((m) => m.name === saved?.model);
    const model = known ? known.name : 'm';
    const can = (known ?? MODELS.find((m) => m.name === 'm'))?.can_set_budget ?? false;
    return { model, turn_budget: can ? (saved?.turn_budget ?? null) : null, mode: saved?.mode ?? 'workspace-write' };
  };
  const pressed_ = (text: string) => chosen.set(text, [...(chosen.get(text) ?? []), settingsNow()]);
  const choose = () => {
    const patch = {
      mode: ['read-only', 'workspace-write', 'full-access'][pick(3)],
      model: ['m', 'n', 'gone'][pick(3)],
      turn_budget: [null, 10, 40][pick(3)],
    };
    L(`  settings ${JSON.stringify(patch)}`);
    mine = { ...mine, ...patch };
    void s.saveSettings(patch);
  };
  const submit = () => {
    const c = cur();
    if (!c.draft) return;
    const open = s.getState().open;
    pressed_(c.draft);
    if (o.box) {
      // A box that writes every change and sends to the chat that was open when Send was pressed. A model
      // check runs in between: the draft goes on changing, and the box can't send a second time.
      if (pressed) return;
      pressed = true;
      const text = c.draft;
      // The box reads the settings when Send is pressed and sends them with the text, as Composer does.
      const run = runDefaults(s.getState().bootstrap);
      L(`  press send in ${JSON.stringify(open)}`);
      ops.push(() => {
        pressed = false;
        L(`  box sends to ${JSON.stringify(open)}`);
        void s.send(text, open, run);
      });
      return;
    }
    if (open.kind === 'chat' && c.running) {
      s.queueText(c.draft);
      return;
    }
    if (open.kind === 'fresh' && c.pending !== null && !o.secondSend) return;
    const text = c.draft;
    if (!o.keepDraft) s.setDraft('');
    void s.send(text);
  };
  const del = () => {
    const keys = Object.keys(s.getState().chats);
    if (!keys.length) return;
    const id = keys[pick(keys.length)];
    const c = s.getState().chats[id];
    const held = c.draft;
    L(`  delete ${id} ${JSON.stringify({ r: c.running, p: c.pending, q: c.queue, d: c.draft })}`);
    s.remove(id).then(
      () => (held.match(/<m\d+>/g) ?? []).forEach((t) => discarded.add(t)),
      () => undefined,
    );
  };
  const user: Array<[string, () => void]> = [
    ['type', type],
    ['type', type],
    ['submit', submit],
    ['submit', submit],
    ['submit', submit],
    ['open', () => {
      const chats = Object.keys(s.getState().chats);
      const id = ['old1', 'old2', ...chats][pick(2 + chats.length)];
      L(`  open ${id}`);
      s.openChat(id);
    }],
    ['new', () => s.newChat(['/a', '/b'][pick(2)])],
    ['fresh', () => {
      const tokens = Object.keys(s.getState().fresh);
      if (tokens.length) s.openFresh(Number(tokens[pick(tokens.length)]));
    }],
    ['settings', choose],
    ['settings', choose],
    ['answer', () => {
      const c = cur();
      if (c.approval) void s.answer(c.approval, 'allow_once');
    }],
  ];
  if (o.folder) {
    user.push(['folder', () => {
      const folder = ['/a', '/b', '/c'][pick(3)];
      L(`  folder ${folder}`);
      s.setWorkspace(folder);
    }]);
  }
  if (o.del) user.push(['del', del]);
  if (o.stop) user.push(['stop', () => void s.stop()]);
  if (o.incView || o.incLive) {
    user.push(['reopen', () => {
      const unread = Object.values(s.getState().chats).filter((c) => c.turns.some((t) => t.incomplete));
      if (!unread.length) return;
      const c = unread[pick(unread.length)];
      L(`  reopen incomplete ${c.id}`);
      s.openChat(c.id);
    }]);
  }

  const op = () => {
    if (ops.length) ops.splice(pick(ops.length), 1)[0]();
  };
  const runFrames = () => frames.splice(0).forEach((f) => f());
  /** When nothing is in flight, no live run may be shown as not running. */
  const quiet = (when: string) => {
    if (ops.length || frames.length || sinks().length) return;
    const st = s.getState();
    for (const c of Object.values(convs)) {
      const v = st.chats[c.id];
      if (c.run && v && !c.deleted && !v.running) bad.push(`${when}: live run shown as not running`);
    }
  };

  for (let i = 0; i < (o.steps ?? 160); i++) {
    const r = rnd();
    if (r < 0.3) {
      const [name, move] = user[pick(user.length)];
      L(`user ${name}`);
      move();
    } else if (r < 0.55) {
      L('engine');
      engine();
    } else if (r < 0.75) {
      L('deliver');
      deliver();
    } else if (r < 0.88) {
      L('frame');
      runFrames();
    } else {
      L('op');
      op();
    }
    await micro();
    quiet('during');
  }
  // Then everything settles: failures stop, every answer is given, every chat is opened again.
  for (let i = 0; i < 4000; i++) {
    for (const c of Object.values(s.getState().chats)) {
      if (c.approval && convs[c.id]?.run?.gate) {
        s.openChat(c.id);
        void s.answer(c.approval, 'allow_once');
      }
    }
    while (ops.length) {
      op();
      await micro();
    }
    engine();
    while (sinks().length) deliver();
    runFrames();
    await micro();
    quiet('after');
    if (i === 50) Object.assign(o, { loadFail: 0, incView: 0, incLive: 0 });
    if (i === 50 || i === 100 || i === 110) Object.keys(s.getState().chats).forEach((id) => s.openChat(id));
    const idle = !ops.length && !frames.length && !sinks().length && !running().some((c) => !c.run!.gate);
    if (i > 120 && idle) break;
  }

  const st = s.getState();
  judge({ state: st, convs, accepted, typedAll, discarded, bad });
  if (trace) {
    const shown = Object.values(st.chats).map((c) => ({
      id: c.id, running: c.running, pending: c.pending, queue: c.queue, draft: c.draft, err: c.error,
      appr: !!c.approval,
      turns: c.turns.map((t) => {
        const steps = t.steps.map((x) => (x.kind === 'tool' ? x.state : x.kind)).join('/');
        return [t.session, t.incomplete, t.end?.status, steps];
      }),
    }));
    L(`END ${JSON.stringify(shown)}`);
  }
  return { bad, log };
}
