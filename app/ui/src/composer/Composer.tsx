// The input box under the chat: the message, the + and permission pill on the left, the model pill
// and Send (Stop during a run) on the right. The queue, the notice and the approval card sit around
// it. The text is the store's draft (`useDraft`); sending is in `useSend`; this file wires them.
import { useCallback, useEffect, useRef, useState, type KeyboardEvent } from 'react';
import { sameConfig } from '../shell/SetupScreen';
import { configSentence, missingFolder, NEW_CHAT_IN_FOLDER } from '../shell/notices';
import { useApi } from '../api/context';
import { useStore } from '../state/context';
import { errorText, runDefaults } from '../state/helpers';
import { useBootstrap, useChatList, useFolderError, useOpenChat, useSettingsError } from '../state/hooks';
import menu from '../shared/menu.module.css';
import { ApprovalCard } from './ApprovalCard';
import { approvalKey } from './approvalKey';
import { Banner } from './Banner';
import { chooseBanner } from './chooseBanner';
import { FilePicker, type PickerHandle } from './FilePicker';
import { Meters } from './Meters';
import { ModePill } from './ModePill';
import { ModelPill } from './ModelPill';
import { PlusMenu } from './PlusMenu';
import { QueueList } from './QueueList';
import { useModelChecks } from './modelChecks';
import { enterKey, recallKey } from './keys';
import { useDraft } from './useDraft';
import { useEscapeStop } from './useEscapeStop';
import { useMention } from './useMention';
import { useOpenFresh } from './useOpenFresh';
import { keyOf } from '../shared/chatKey';
import { focusBox } from '../shared/focusBox';
import { useChatFacts } from './useChatFacts';
import { useSend } from './useSend';
import styles from './composer.module.css';

const WINDOW_CHECK_MS = 10_000;
const NO_MODEL_NOTE = 'No model is ready to use, so nothing can be sent. Choose one in the model menu.';

export function Composer() {
  const store = useStore();
  const api = useApi();
  const boot = useBootstrap();
  const list = useChatList();
  const open = useOpenChat();
  const fresh = useOpenFresh();
  // Only the fields the box draws are read, so a streaming answer does not draw the box again.
  const id = open.kind === 'chat' ? open.id : '';
  const chat = useChatFacts(id);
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
  const lastCall = chat?.lastCall;
  // The meter reads the window of the model that made the last call, not the selected one.
  const lastWindow = models.find((m) => m.name === chat?.lastModel)?.context_window ?? 0;
  // The open chat's last message: the one being started, else the last turn's goal (also after a reopen).
  const lastGoal = chat?.pending ?? chat?.lastGoal ?? '';
  const storeError = chat?.error ?? fresh?.error ?? null;
  const storeRetry = chat?.retry ?? fresh?.retry ?? false;

  const draft = useDraft(key, draftText, store);
  const { submit, checking } = useSend({
    api,
    store,
    draft,
    canSend,
    running,
    key,
  });
  const { picker, closePicker, pick, mention: openMention, onInput, search } = useMention(draft, api, workspace);
  const pickerRef = useRef<PickerHandle>(null);
  const cardRef = useRef<HTMLDivElement>(null);
  const lastCheck = useRef(0);
  const [plusOpen, setPlusOpen] = useState(false);
  const folderError = useFolderError();
  const [settingsShut, setSettingsShut] = useState<string | null>(null);
  const [configError, setConfigError] = useState<string | null>(null);
  const { checks, checkOne, checkAll } = useModelChecks();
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

  useEscapeStop(running, store);
  // The box takes the focus when the window is ready (this mounts then), when the open chat changes
  // and when the approval card goes. The rule is in shared/focusBox.ts.
  useEffect(() => {
    focusBox();
    // What was open for the chat that was left (the + menu, the file picker) closes with it.
    setPlusOpen(false);
    closePicker();
  }, [key, closePicker]);
  const hadCard = useRef(false);
  useEffect(() => {
    if (hadCard.current && approval === undefined) focusBox();
    hadCard.current = approval !== undefined;
  }, [approval]);

  const chooseFolder = async () => {
    setPlusOpen(false);
    await store.chooseFolder();
    focusBox();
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
    const enter = enterKey({ key: e.key, shiftKey: e.shiftKey, isComposing: false, keyCode: e.keyCode }, el.value);
    if (enter === 'send') {
      e.preventDefault();
      void submit();
    } else if (e.key === 'Enter' && !e.shiftKey) {
      // Enter in an empty box sends nothing and adds no blank line.
      e.preventDefault();
    }
  };

  const settingsMessage = settingsError !== null && settingsError !== settingsShut ? settingsError : null;
  const setupMessage = setup?.state === 'invalid' || setup?.state === 'missing' ? configSentence(setup) : null;
  const retryConfig = async () => {
    try {
      setConfigError(null);
      await store.reloadConfig();
      // Never silent: when the file is still the way it was, the banner says so.
      const next = store.getState().bootstrap?.config;
      if (next && setup && next.state !== 'ready' && sameConfig(next, setup)) setConfigError('Still the same.');
    } catch (e) {
      setConfigError(errorText(e));
    }
  };
  // A chat the engine blocked, in a folder that is still there, can start again in that folder.
  const choice = chooseBanner({
    storeError,
    storeRetry,
    settingsError: settingsMessage,
    folderError,
    configError,
    blocked,
    canStartInFolder: Boolean(chat?.blockedReason) && listed?.workspace_exists !== false,
    setupMessage,
  });
  const closers = {
    store: () => store.dismissError(),
    settings: () => setSettingsShut(settingsMessage),
    folder: () => store.dismissFolderError(),
    config: () => setConfigError(null),
  };
  const banner = choice && {
    message: choice.message,
    retryLabel: choice.retryLabel,
    onRetry: choice.retry === 'send' ? (draft.hasText ? () => void submit() : undefined) : choice.retry === 'config' ? () => void retryConfig() : undefined,
    onClose: choice.close ? closers[choice.close] : undefined,
    action: choice.action ? { label: NEW_CHAT_IN_FOLDER, onClick: () => store.newChat(workspace) } : undefined,
  };

  const openModels = () => {
    lastCheck.current = Date.now();
    checkAll(models.map((m) => m.name));
  };

  return (
    <section className={styles.dock} aria-label="Message">
      {banner && (
        <Banner message={banner.message} onRetry={banner.onRetry} retryLabel={banner.retryLabel} action={banner.action} onClose={banner.onClose} />
      )}
      {queue.length > 0 && <QueueList queue={queue} pillMode={defaults.mode} onRemove={open.kind === 'chat' ? (i) => store.removeQueued(i) : undefined} />}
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
        {noModel && <p className={menu.note}>{NO_MODEL_NOTE}</p>}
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
            onMention={() => {
              setPlusOpen(false);
              openMention();
            }}
            onChooseFolder={() => void chooseFolder()}
            onClose={() => setPlusOpen(false)}
            returnFocus={focusBox}
          />
          <ModePill mode={defaults.mode} running={running} onChoose={(m) => void store.saveSettings({ mode: m })} onDone={focusBox} />
          <span className={styles.spacer} />
          <ModelPill
            models={models}
            current={ready ? defaults.model : ''}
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
            <button type="button" className={styles.stopButton} aria-label="Stop" onClick={(e) => e.detail <= 1 && void store.stop()}>
              ■
            </button>
          )}
          {/* Send keeps its place during a run, so a second click never lands on Stop. */}
          <button
            type="button"
            className={styles.send}
            aria-label="Send"
            disabled={!draft.hasText || checking || (!running && !canSend)}
            onClick={(e) => {
              // The second click of a double click on the approval card can land here.
              if (e.detail > 1) return;
              void submit();
              focusBox();
            }}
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
        onClose={closePicker}
      />
    </section>
  );
}
