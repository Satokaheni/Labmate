// The input box under the chat: the message, the + and permission pill on the left, the model pill
// and Send (Stop during a run) on the right. The queue, the notice and the approval card sit around
// it. The text is the store's draft (`useDraft`); sending is in `useSend`; this file wires them.
import { useCallback, useEffect, useRef, useState, type KeyboardEvent } from 'react';
import { missingFolder, NEW_CHAT_IN_FOLDER } from '../shell/notices';
import { useApi } from '../api/context';
import { useStore } from '../state/context';
import { runDefaults } from '../state/helpers';
import { useBootstrap, useChat, useChatList, useOpenChat, useSettingsError } from '../state/hooks';
import { errorText } from '../state/helpers';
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
import { keyOf, useSend } from './useSend';
import styles from './composer.module.css';

/** The file picker, open from an "@" typed in the box, from `start` to the caret. */
interface Picker {
  query: string;
  start: number;
}

const WINDOW_CHECK_MS = 10_000;
const NO_MODEL_NOTE = 'No model is ready to use, so nothing can be sent. Choose one in the model menu.';

/** Whether a menu or the picker is open: an Esc then closes it, and does not count toward a stop. */
function menuIsOpen(): boolean {
  if (document.querySelector('dialog[open], .frame[data-drawer="open"]')) return true;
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
  const blocked = open.kind === 'chat' ? (chat?.blockedReason ?? (listed && !listed.workspace_exists ? missingFolder(listed.workspace) : null)) : null;
  const folderLocked = open.kind === 'chat' || (fresh?.pending ?? null) !== null;
  // Nothing is claimed about the model or the folder before the start is done.
  const setup = boot?.config ?? null;
  const ready = setup?.state === 'ready';
  const noModel = ready && defaults.model === '';
  const canSend = ready && (open.kind === 'chat' ? blocked === null : workspace !== '') && !noModel;
  const settingsError = useSettingsError();
  const key = keyOf(open);
  const draftText = chat?.draft ?? fresh?.draft ?? '';
  const running = chat?.running ?? false;
  const approval = running ? chat?.approval : undefined;
  const queue = chat?.queue ?? fresh?.queue ?? [];
  const lastTurn = chat?.turns.slice().reverse().find((t) => t.lastCall);
  const lastCall = lastTurn?.lastCall;
  // The meter reads the window of the model that made the last call, not the selected one.
  const lastWindow = models.find((m) => m.name === lastTurn?.model)?.context_window ?? 0;
  // The open chat's last message: the one being started, else the last turn's goal (also after a reopen).
  const lastGoal = chat?.pending ?? chat?.turns.at(-1)?.goal ?? '';
  const storeError = chat?.error ?? fresh?.error ?? null;
  const storeRetry = chat?.retry ?? fresh?.retry ?? false;

  const draft = useDraft(key, draftText, store);
  const { submit, checking, notice, setNotice } = useSend({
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
  const [picker, setPicker] = useState<Picker | null>(null);
  const [plusOpen, setPlusOpen] = useState(false);
  const [folderError, setFolderError] = useState<string | null>(null);
  const [settingsShut, setSettingsShut] = useState<string | null>(null);
  const [configError, setConfigError] = useState<string | null>(null);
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

  const focusBox = () => draft.textRef.current?.focus();

  const pick = (path: string) => {
    const el = draft.textRef.current;
    if (!el || !picker) return;
    const caret = el.selectionStart;
    // The caret moved before the "@": the word is no longer the one the picker was opened for.
    if (caret <= picker.start || el.value[picker.start] !== '@') {
      setPicker(null);
      return;
    }
    const token = /\s/.test(path) ? `"${path}"` : path;
    const insert = `@${token} `;
    el.value = el.value.slice(0, picker.start) + insert + el.value.slice(caret);
    const at = picker.start + insert.length;
    el.setSelectionRange(at, at);
    draft.commit();
    setPicker(null);
    el.focus();
  };

  // "Mention a file" puts an "@" at the caret and opens the same picker as typing one.
  const mention = () => {
    setPlusOpen(false);
    const el = draft.textRef.current;
    if (!el) return;
    const at = el.selectionStart;
    // A space comes first, unless the caret is at the start or after a space: "in@file" is not a mention.
    const before = el.value.slice(0, at);
    const lead = before === '' || /\s$/.test(before) ? '' : ' ';
    el.setRangeText(`${lead}@`, at, at, 'end');
    draft.commit();
    setPicker({ query: '', start: at + lead.length });
    el.focus();
  };

  const chooseFolder = async () => {
    setPlusOpen(false);
    try {
      const path = await api.chooseFolder();
      if (path) store.setWorkspace(path);
    } catch (e) {
      setFolderError(errorText(e));
    }
    focusBox();
  };

  const search = useCallback((query: string) => api.searchFiles(workspace, query), [api, workspace]);

  const onInput = () => {
    const el = draft.textRef.current;
    if (!el) return;
    draft.commit();
    const caret = el.selectionStart;
    const m = /(^|\s)@([^\s@]*)$/.exec(el.value.slice(0, caret));
    if (m) setPicker({ query: m[2], start: caret - m[2].length - 1 });
    else if (picker) setPicker(null);
  };

  const onKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    // An input method's keys are its own: nothing here, not even the picker, may use them.
    if (e.nativeEvent.isComposing || e.keyCode === 229) return;
    // A held Enter sends nothing and adds no blank line; held arrows reach the picker.
    if (e.repeat && e.key === 'Enter') {
      e.preventDefault();
      return;
    }
    const el = e.currentTarget;
    if (picker && pickerRef.current?.key(e)) return;
    if (recallKey({ key: e.key, isComposing: false }, el.value) && lastGoal !== '') {
      e.preventDefault();
      draft.setText(lastGoal);
      return;
    }
    if (enterKey({ key: e.key, shiftKey: e.shiftKey, isComposing: false, keyCode: e.keyCode }, el.value) === 'send') {
      e.preventDefault();
      void submit();
    }
  };

  // A notice belongs to the chat it was made for; a store error shows on its own chat too.
  const noticeHere = notice !== null && notice.key === key ? notice : null;
  const settingsMessage = settingsError !== null && settingsError !== settingsShut ? settingsError : null;
  const setupMessage = setup?.state === 'invalid' ? setup.message : setup?.state === 'missing' ? 'Labmate has no harness config.' : null;
  const retryConfig = async () => {
    try {
      setConfigError(null);
      await store.reloadConfig();
    } catch (e) {
      setConfigError(errorText(e));
    }
  };
  // A chat the engine blocked, in a folder that is still there, can start again in that folder.
  const folderHere = listed?.workspace_exists !== false;
  const banner = noticeHere
    ? { message: noticeHere.message, onRetry: () => void submit(), onClose: () => setNotice(null) }
    : storeError !== null
      ? { message: storeError, onRetry: storeRetry ? () => void submit() : undefined, onClose: () => store.dismissError() }
      : settingsMessage !== null
        ? { message: settingsMessage, onRetry: undefined, onClose: () => setSettingsShut(settingsMessage) }
        : folderError !== null
          ? { message: folderError, onRetry: undefined, onClose: () => setFolderError(null) }
          : configError !== null
            ? { message: configError, onRetry: undefined, onClose: () => setConfigError(null) }
            : blocked
              ? {
                  message: blocked,
                  onRetry: undefined,
                  onClose: undefined,
                  action: chat?.blockedReason && folderHere ? { label: NEW_CHAT_IN_FOLDER, onClick: () => store.newChat(workspace) } : undefined,
                }
              : setupMessage !== null
                ? { message: setupMessage, retryLabel: 'Try again', onRetry: () => void retryConfig(), onClose: undefined }
                : null;

  const openModels = () => {
    lastCheck.current = Date.now();
    checkAll(models.map((m) => m.name));
  };

  return (
    <section className={styles.dock} aria-label="Message">
      {banner && (
        <Banner message={banner.message} onRetry={banner.onRetry} retryLabel={banner.retryLabel} action={banner.action} onClose={banner.onClose} />
      )}
      {queue.length > 0 && <QueueList queue={queue} onRemove={open.kind === 'chat' ? (i) => store.removeQueued(i) : undefined} />}
      {approval && (
        <ApprovalCard
          key={approvalKey(approval)}
          approval={approval}
          onAnswer={(answer) => store.answer(approval, answer)}
          onStop={() => void store.stop()}
        />
      )}
      <div ref={cardRef} className={styles.card} hidden={approval !== undefined}>
        {ready && !canSend && open.kind === 'fresh' && workspace === '' && (
          <button type="button" className={styles.folder} onClick={() => void chooseFolder()}>
            Choose a folder to work in
          </button>
        )}
        {noModel && <p className={styles.note}>{NO_MODEL_NOTE}</p>}
        <textarea
          ref={draft.textRef}
          className={styles.text}
          aria-label="Message Labmate"
          placeholder="Ask Labmate, or give it a goal…"
          rows={1}
          onInput={onInput}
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
          {/* Send keeps its place during a run, so a second click never lands on Stop. */}
          <button
            type="button"
            className={styles.send}
            aria-label="Send"
            disabled={!draft.hasText || checking || (!running && !canSend)}
            onClick={() => void submit()}
          >
            ↑
          </button>
        </div>
      </div>
      <Meters lastCall={lastCall} contextWindow={lastWindow} />
      <FilePicker
        ref={pickerRef}
        open={picker !== null}
        anchor={cardRef.current}
        align="left"
        query={picker?.query ?? ''}
        search={search}
        onPick={pick}
        onClose={() => setPicker(null)}
      />
    </section>
  );
}
