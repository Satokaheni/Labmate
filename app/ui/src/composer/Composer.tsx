// The input box under the chat: the message, the + and permission pill on the left, the model pill
// and Send (Stop during a run) on the right. The queue, the notice and the approval card sit around
// it. The box is not controlled by the store on each key: the draft is written on blur, on send,
// on a switch of chat, and when an approval card appears.
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent } from 'react';
import { useApi } from '../api/context';
import { useStore } from '../state/context';
import { runDefaults } from '../state/helpers';
import { useBootstrap, useChat, useChatList, useOpenChat } from '../state/hooks';
import type { Chat } from '../state/types';
import { ApprovalCard } from './ApprovalCard';
import { Banner } from './Banner';
import { FilePicker, type PickerHandle } from './FilePicker';
import { Meters } from './Meters';
import { ModePill } from './ModePill';
import { ModelPill } from './ModelPill';
import { PlusMenu } from './PlusMenu';
import { QueueList } from './QueueList';
import { checkNow, useModelChecks } from './modelChecks';
import { enterKey, escapeKey, recallKey, sendable } from './keys';
import { useOpenFresh } from './useOpenFresh';
import styles from './composer.module.css';

/** The file picker: from the + menu ('menu') or from an "@" typed in the box ('typed', from `start`). */
interface Picker {
  mode: 'menu' | 'typed';
  query: string;
  start: number;
}

/** A notice the box raised itself: a model that did not answer. Retry checks again, then sends. */
interface Notice {
  message: string;
}

const WINDOW_CHECK_MS = 10_000;
const BLOCKED_NOTE = "This chat's folder is gone, so it can be read but not continued.";

function grow(el: HTMLTextAreaElement) {
  el.style.height = 'auto';
  el.style.height = `${el.scrollHeight}px`;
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
  const draft = chat?.draft ?? fresh?.draft ?? '';
  const running = chat?.running ?? false;
  const approval = running ? chat?.approval : undefined;
  const queue = chat?.queue ?? [];
  const lastCall = chat?.turns.slice().reverse().find((t) => t.lastCall)?.lastCall;
  const storeError = chat?.error ?? fresh?.error ?? null;

  const textRef = useRef<HTMLTextAreaElement>(null);
  const cardRef = useRef<HTMLDivElement>(null);
  const pickerRef = useRef<PickerHandle>(null);
  const synced = useRef({ key: '', draft: '' });
  const lastSent = useRef<string | null>(null);
  const escAt = useRef<number | null>(null);
  const lastCheck = useRef(0);
  const [hasText, setHasText] = useState(false);
  const [checking, setChecking] = useState(false);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [dismissed, setDismissed] = useState<string | null>(null);
  const [picker, setPicker] = useState<Picker | null>(null);
  const [plusOpen, setPlusOpen] = useState(false);
  const { checks, checkOne, checkAll } = useModelChecks();

  // Writes what the box shows into the store, when it differs from what the store has.
  const flush = () => {
    const el = textRef.current;
    if (!el || el.value === synced.current.draft) return;
    synced.current = { key, draft: el.value };
    store.setDraft(el.value);
  };

  // Shows the store's draft when the chat changes, or when the store's draft changes under the box
  // (a failed send gives its text back). Text typed since the last write stays, after the text back.
  useLayoutEffect(() => {
    const el = textRef.current;
    if (!el) return;
    const prev = synced.current;
    if (prev.key !== key) {
      el.value = draft;
    } else if (draft !== prev.draft && el.value !== draft) {
      const typed = el.value;
      el.value = typed.trim() === '' || typed === prev.draft ? draft : `${draft}\n\n${typed}`;
    }
    synced.current = { key, draft };
    grow(el);
    setHasText(el.value.trim() !== '');
  }, [key, draft]);

  // An approval card replaces the box: the draft is written before it hides.
  useLayoutEffect(() => {
    if (approval) flush();
  });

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

  const focusBox = () => textRef.current?.focus();

  const clearBox = () => {
    const el = textRef.current;
    if (el) {
      el.value = '';
      grow(el);
    }
    synced.current = { key, draft: '' };
    setHasText(false);
  };

  // Sends the box's text: a run takes it as the next message; otherwise the model is checked first,
  // and a model that does not answer keeps the text in the box with the reason.
  const submit = async () => {
    const el = textRef.current;
    if (!el) return;
    const text = el.value;
    if (!sendable(text)) return;
    if (running) {
      clearBox();
      lastSent.current = text;
      store.queueText(text);
      return;
    }
    if (!canSend || checking) return;
    setChecking(true);
    const result = await checkNow(api, defaults.model);
    setChecking(false);
    if (!result.answers) {
      setNotice({ message: result.detail });
      return;
    }
    setNotice(null);
    lastSent.current = text;
    clearBox();
    store.setDraft('');
    await store.send(text);
  };

  const shownError = storeError !== null && storeError !== dismissed ? storeError : null;
  const banner = notice
    ? { message: notice.message, onRetry: () => void submit(), onClose: () => setNotice(null) }
    : shownError
      ? { message: shownError, onRetry: () => void submit(), onClose: () => setDismissed(shownError) }
      : blocked
        ? { message: blocked, onRetry: undefined, onClose: undefined }
        : null;

  const closePicker = () => {
    const menu = picker?.mode === 'menu';
    setPicker(null);
    if (menu) focusBox();
  };

  const pick = (path: string) => {
    const el = textRef.current;
    if (!el || !picker) return;
    const caret = el.selectionStart;
    const start = picker.mode === 'typed' ? picker.start : caret;
    const insert = `@${path} `;
    el.value = el.value.slice(0, start) + insert + el.value.slice(caret);
    const at = start + insert.length;
    el.setSelectionRange(at, at);
    grow(el);
    setHasText(true);
    setPicker(null);
    el.focus();
  };

  const mention = () => {
    setPlusOpen(false);
    const el = textRef.current;
    setPicker({ mode: 'menu', query: '', start: el?.selectionStart ?? 0 });
  };

  const chooseFolder = async () => {
    setPlusOpen(false);
    const path = await api.chooseFolder();
    if (!path) return;
    flush();
    store.newChat(path);
  };

  const search = useCallback((query: string) => api.searchFiles(workspace, query), [api, workspace]);

  const onInput = () => {
    const el = textRef.current;
    if (!el) return;
    grow(el);
    setHasText(el.value.trim() !== '');
    const caret = el.selectionStart;
    const m = /(^|\s)@([^\s@]*)$/.exec(el.value.slice(0, caret));
    if (m) setPicker({ mode: 'typed', query: m[2], start: caret - m[2].length - 1 });
    else if (picker?.mode === 'typed') setPicker(null);
  };

  const onKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    const el = e.currentTarget;
    if (picker?.mode === 'typed' && pickerRef.current?.key(e)) return;
    if (e.key === 'Escape') {
      if (!running) return;
      const step = escapeKey(escAt.current, Date.now());
      escAt.current = step.at;
      if (step.stop) void store.stop();
      return;
    }
    if (recallKey({ key: e.key, isComposing: e.nativeEvent.isComposing }, el.value) && lastSent.current !== null) {
      e.preventDefault();
      el.value = lastSent.current;
      grow(el);
      setHasText(true);
      return;
    }
    if (enterKey({ key: e.key, shiftKey: e.shiftKey, isComposing: e.nativeEvent.isComposing, keyCode: e.keyCode }, el.value) === 'send') {
      e.preventDefault();
      void submit();
    }
  };

  const openModels = () => {
    lastCheck.current = Date.now();
    checkAll(models.map((m) => m.name));
  };

  return (
    <section className={styles.dock} aria-label="Message">
      {banner && <Banner message={banner.message} onRetry={banner.onRetry} onClose={banner.onClose} />}
      {queue.length > 0 && <QueueList queue={queue} onRemove={(i) => store.removeQueued(i)} />}
      {approval && (
        <ApprovalCard approval={approval} onAnswer={(answer) => store.answer(approval.callId, answer)} onStop={() => void store.stop()} />
      )}
      <div ref={cardRef} className={styles.card} hidden={approval !== undefined}>
        {!canSend && open.kind === 'fresh' && (
          <button type="button" className={styles.folder} onClick={() => void chooseFolder()}>
            Choose a folder to work in
          </button>
        )}
        <textarea
          ref={textRef}
          className={styles.text}
          aria-label="Message Labmate"
          placeholder="Ask Labmate, or give it a goal…"
          rows={1}
          onInput={onInput}
          onBlur={flush}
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
          />
          <ModePill
            mode={defaults.mode}
            running={running}
            onChoose={(m) => void store.saveSettings({ mode: m })}
            onDone={focusBox}
          />
          <span className={styles.spacer} />
          <ModelPill
            models={models}
            current={defaults.model}
            budget={defaults.turn_budget}
            canSetBudget={selected?.can_set_budget ?? false}
            checks={checks}
            onOpen={openModels}
            onChoose={(name) => void store.saveSettings({ model: name })}
            onBudget={(b) => void store.saveSettings({ turn_budget: b })}
            onDone={focusBox}
          />
          {running && !hasText ? (
            <button type="button" className={styles.stopButton} aria-label="Stop" onClick={() => void store.stop()}>
              ■
            </button>
          ) : (
            <button
              type="button"
              className={styles.send}
              aria-label="Send"
              disabled={!hasText || checking || (!running && !canSend)}
              onClick={() => void submit()}
            >
              ↑
            </button>
          )}
        </div>
      </div>
      <Meters lastCall={lastCall} contextWindow={selected?.context_window ?? 0} />
      <FilePicker
        ref={pickerRef}
        open={picker !== null}
        anchor={cardRef.current}
        query={picker?.query ?? ''}
        search={search}
        focusList={picker?.mode === 'menu'}
        onPick={pick}
        onClose={closePicker}
      />
    </section>
  );
}
