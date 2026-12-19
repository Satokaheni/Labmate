// The input box under the chat: the message, the + and permission pill on the left, the model pill
// and Send (Stop during a run) on the right. The queue, the notice and the approval card sit around
// it. The text lives in `useDraft`, and sending in `useSend`; this file wires them to the store.
import { useCallback, useEffect, useRef, useState, type KeyboardEvent } from 'react';
import { useApi } from '../api/context';
import { useStore } from '../state/context';
import { runDefaults } from '../state/helpers';
import { useBootstrap, useChat, useChatList, useOpenChat } from '../state/hooks';
import type { Chat } from '../state/types';
import { ApprovalCard } from './ApprovalCard';
import { approvalKey } from './approvalKey';
import { Banner } from './Banner';
import { FilePicker, type PickerHandle } from './FilePicker';
import { Meters } from './Meters';
import { ModePill } from './ModePill';
import { ModelPill } from './ModelPill';
import { PlusMenu } from './PlusMenu';
import { QueueList } from './QueueList';
import { useModelChecks } from './modelChecks';
import { enterKey, escapeKey, recallKey } from './keys';
import { useDraft } from './useDraft';
import { useOpenFresh } from './useOpenFresh';
import { useSend } from './useSend';
import styles from './composer.module.css';

/** The file picker, open from an "@" typed in the box, from `start` to the caret. */
interface Picker {
  query: string;
  start: number;
}

const WINDOW_CHECK_MS = 10_000;
const BLOCKED_NOTE = "This chat's folder is gone, so it can be read but not continued.";

/** Whether a menu or the picker is open: an Esc then closes it, and does not count toward a stop. */
function menuIsOpen(): boolean {
  return Array.from(document.querySelectorAll('[popover]')).some((el) => {
    try {
      return el.matches(':popover-open');
    } catch {
      return false;
    }
  });
}

export function Composer() {
  const store = useStore();
  const api = useApi();
  const boot = useBootstrap();
  const list = useChatList();
  const open = useOpenChat();
  const fresh = useOpenFresh();
  const chat: Chat | undefined = useChat(open.kind === 'chat' ? open.id : '');
  const listed = open.kind === 'chat' ? list.find((c) => c.id === open.id) : undefined;

  const defaults = runDefaults(boot);
  const models = boot?.config.state === 'ready' ? boot.config.models : [];
  const selected = models.find((m) => m.name === defaults.model);
  const workspace = open.kind === 'chat' ? (listed?.workspace ?? '') : (fresh?.workspace ?? '');
  const blocked = open.kind === 'chat' ? (chat?.blockedReason ?? (listed && !listed.workspace_exists ? BLOCKED_NOTE : null)) : null;
  const folderLocked = open.kind === 'chat' || (fresh?.pending ?? null) !== null;
  const canSend = (open.kind === 'chat' ? blocked === null : workspace !== '') && defaults.model !== '';
  const key = open.kind === 'chat' ? `chat:${open.id}` : `fresh:${fresh?.token ?? 0}`;
  const draftText = chat?.draft ?? fresh?.draft ?? '';
  const running = chat?.running ?? false;
  const approval = running ? chat?.approval : undefined;
  const queue = chat?.queue ?? [];
  const lastTurn = chat?.turns.slice().reverse().find((t) => t.lastCall);
  const lastCall = lastTurn?.lastCall;
  // The meter reads the window of the model that made the last call, not the selected one.
  const lastWindow = models.find((m) => m.name === lastTurn?.model)?.context_window ?? 0;
  const storeError = chat?.error ?? fresh?.error ?? null;

  const draft = useDraft(key, draftText, store);
  const { submit, checking, notice, setNotice, lastSent } = useSend({
    api,
    store,
    draft,
    model: defaults.model,
    canSend,
    running,
  });
  const pickerRef = useRef<PickerHandle>(null);
  const cardRef = useRef<HTMLDivElement>(null);
  const escAt = useRef<number | null>(null);
  const lastCheck = useRef(0);
  const [dismissed, setDismissed] = useState<string | null>(null);
  const [picker, setPicker] = useState<Picker | null>(null);
  const [plusOpen, setPlusOpen] = useState(false);
  const { checks, checkOne, checkAll } = useModelChecks();
  const live = useRef({ running, store });
  useEffect(() => {
    live.current = { running, store };
  });

  // Esc twice stops a live run wherever focus is in the window. A key held down is one press; Esc
  // that closes a menu or the picker is not counted.
  useEffect(() => {
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (e.key !== 'Escape' || e.repeat || e.isComposing || e.keyCode === 229 || e.defaultPrevented) return;
      if (!live.current.running || menuIsOpen()) return;
      const step = escapeKey(escAt.current, Date.now());
      escAt.current = step.at;
      if (step.stop) void live.current.store.stop();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  const checkChosen = useCallback(() => {
    if (!defaults.model) return;
    lastCheck.current = Date.now();
    checkOne(defaults.model);
  }, [defaults.model, checkOne]);

  // Coming back to the window re-checks the chosen model, at most every 10 s.
  useEffect(() => {
    const onFocus = () => {
      if (Date.now() - lastCheck.current >= WINDOW_CHECK_MS) checkChosen();
    };
    window.addEventListener('focus', onFocus);
    return () => window.removeEventListener('focus', onFocus);
  }, [checkChosen]);

  // An approval card replaces the box: the text is written before the box hides.
  useEffect(() => {
    if (approval) draft.flush();
  });

  const focusBox = () => draft.textRef.current?.focus();

  const closePicker = () => setPicker(null);

  const pick = (path: string) => {
    const el = draft.textRef.current;
    if (!el || !picker) return;
    const caret = el.selectionStart;
    // The caret moved before the "@": the word is no longer the one the picker was opened for.
    if (caret < picker.start || el.value[picker.start] !== '@') {
      setPicker(null);
      return;
    }
    const token = /\s/.test(path) ? `"${path}"` : path;
    const insert = `@${token} `;
    el.value = el.value.slice(0, picker.start) + insert + el.value.slice(caret);
    const at = picker.start + insert.length;
    el.setSelectionRange(at, at);
    draft.changed();
    setPicker(null);
    el.focus();
  };

  // "Mention a file" puts an "@" at the caret and opens the same picker as typing one.
  const mention = () => {
    setPlusOpen(false);
    const el = draft.textRef.current;
    if (!el) return;
    const at = el.selectionStart;
    el.setRangeText('@', at, at, 'end');
    draft.changed();
    setPicker({ query: '', start: at });
    el.focus();
  };

  const chooseFolder = async () => {
    setPlusOpen(false);
    const path = await api.chooseFolder();
    if (!path) return;
    draft.flush();
    store.newChat(path);
  };

  const search = useCallback((query: string) => api.searchFiles(workspace, query), [api, workspace]);

  const onInput = () => {
    const el = draft.textRef.current;
    if (!el) return;
    draft.changed();
    const caret = el.selectionStart;
    const m = /(^|\s)@([^\s@]*)$/.exec(el.value.slice(0, caret));
    if (m) setPicker({ query: m[2], start: caret - m[2].length - 1 });
    else if (picker) setPicker(null);
  };

  const onKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    // An input method's keys are its own: nothing here, not even the picker, may use them.
    if (e.nativeEvent.isComposing || e.keyCode === 229 || e.repeat) return;
    const el = e.currentTarget;
    if (picker && pickerRef.current?.key(e)) return;
    if (recallKey({ key: e.key, isComposing: false }, el.value) && lastSent.current !== null) {
      e.preventDefault();
      draft.setText(lastSent.current);
      return;
    }
    if (enterKey({ key: e.key, shiftKey: e.shiftKey, isComposing: false, keyCode: e.keyCode }, el.value) === 'send') {
      e.preventDefault();
      void submit();
    }
  };

  const shownError = storeError !== null && storeError !== dismissed ? storeError : null;
  const banner = notice
    ? { message: notice.message, onRetry: () => void submit(), onClose: () => setNotice(null) }
    : shownError
      ? { message: shownError, onRetry: () => void submit(), onClose: () => setDismissed(shownError) }
      : blocked
        ? { message: blocked, onRetry: undefined, onClose: undefined }
        : null;

  const openModels = () => {
    lastCheck.current = Date.now();
    checkAll(models.map((m) => m.name));
  };

  return (
    <section className={styles.dock} aria-label="Message">
      {banner && <Banner message={banner.message} onRetry={banner.onRetry} onClose={banner.onClose} />}
      {queue.length > 0 && <QueueList queue={queue} onRemove={(i) => store.removeQueued(i)} />}
      {approval && (
        <ApprovalCard
          key={approvalKey(approval)}
          approval={approval}
          onAnswer={(answer) => store.answer(approval.callId, answer)}
          onStop={() => void store.stop()}
        />
      )}
      <div ref={cardRef} className={styles.card} hidden={approval !== undefined}>
        {!canSend && open.kind === 'fresh' && workspace === '' && (
          <button type="button" className={styles.folder} onClick={() => void chooseFolder()}>
            Choose a folder to work in
          </button>
        )}
        <textarea
          ref={draft.textRef}
          className={styles.text}
          aria-label="Message Labmate"
          placeholder="Ask Labmate, or give it a goal…"
          rows={1}
          onInput={onInput}
          onBlur={draft.flush}
          onKeyDown={onKeyDown}
        />
        <div className={styles.row}>
          <PlusMenu
            open={plusOpen}
            onOpen={setPlusOpen}
            canMention={workspace !== ''}
            folderLocked={folderLocked}
            onMention={mention}
            onChooseFolder={() => void chooseFolder()}
            onClose={() => setPlusOpen(false)}
            returnFocus={focusBox}
          />
          <ModePill mode={defaults.mode} running={running} onChoose={(m) => void store.saveSettings({ mode: m })} onDone={focusBox} />
          <span className={styles.spacer} />
          <ModelPill
            models={models}
            current={defaults.model}
            budget={defaults.turn_budget}
            canSetBudget={selected?.can_set_budget ?? false}
            running={running}
            checks={checks}
            onOpen={openModels}
            onChoose={(name) => void store.saveSettings({ model: name })}
            onBudget={(b) => void store.saveSettings({ turn_budget: b })}
            onDone={focusBox}
          />
          {running && (
            <button type="button" className={styles.stopButton} aria-label="Stop" onClick={() => void store.stop()}>
              ■
            </button>
          )}
          {(!running || draft.hasText) && (
            <button
              type="button"
              className={styles.send}
              aria-label="Send"
              disabled={!draft.hasText || checking || (!running && !canSend)}
              onClick={() => void submit()}
            >
              ↑
            </button>
          )}
        </div>
      </div>
      <Meters lastCall={lastCall} contextWindow={lastWindow} />
      <FilePicker
        ref={pickerRef}
        open={picker !== null}
        anchor={cardRef.current}
        query={picker?.query ?? ''}
        search={search}
        onPick={pick}
        onClose={closePicker}
      />
    </section>
  );
}
