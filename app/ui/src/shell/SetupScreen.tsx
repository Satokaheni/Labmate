// The window before anything is set up: no harness config yet, or one that is not usable. It says
// which folder to pick or fix, and what the next step is. The layout is shared with the start-up failure.
import { useEffect, useState, type ReactNode } from 'react';
import type { ConfigState } from '../bindings/ConfigState';
import { useApi } from '../api/context';
import { useStore } from '../state/context';
import { useSettingsError } from '../state/hooks';
import { errorText } from '../state/helpers';
import { Mark } from './Mark';

export const HARNESS_LINE = 'In the Labmate repo that is harness/config.';
const STILL_MS = 2500;

export function SetupLayout({ children }: { children: ReactNode }) {
  return (
    <div className="setup">
      <div className="setup-titlebar" data-tauri-drag-region />
      <div className="setup-body">
        <Mark size={40} />
        {children}
      </div>
    </div>
  );
}

export const sameConfig = (a: ConfigState, b: ConfigState): boolean =>
  a.state === b.state &&
  (a.state === 'ready' || b.state === 'ready' || (a.path === b.path && (a.state === 'missing' || a.message === (b as { message: string }).message)));

/** The screen for a config that is missing or not usable. Nothing here reads the disk; Try again asks the store to. */
/** What the window says about the config: which folder, what is wrong, and where the file is. */
function ConfigWords({ config, chosen }: { config: ConfigState; chosen: string | null }) {
  if (config.state === 'missing') {
    return (
      <>
        <h1 className="setup-title">Choose Labmate&apos;s config folder</h1>
        <p className="setup-text">
          {chosen !== null ? `${chosen} has no harness.toml.` : 'Labmate needs the folder that holds harness.toml and models.toml.'}{' '}
          {HARNESS_LINE}
        </p>
        {chosen === null && <p className="setup-small">It looked in {config.path}.</p>}
      </>
    );
  }
  if (config.state === 'invalid') {
    return (
      <>
        <h1 className="setup-title">Labmate couldn&apos;t read its config</h1>
        <p className="setup-text">{config.message}</p>
        <p className="setup-small">{`The file is in ${config.path}. Fix it and press Try again${config.from_env ? '.' : ', or choose another folder.'}`}</p>
      </>
    );
  }
  return null;
}

export function SetupScreen({ config }: { config: ConfigState }) {
  const api = useApi();
  const store = useStore();
  const settingsError = useSettingsError();
  const [chosen, setChosen] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [still, setStill] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!still) return;
    const timer = setTimeout(() => setStill(false), STILL_MS);
    return () => clearTimeout(timer);
  }, [still]);

  const choose = async () => {
    setBusy(true);
    setError(null);
    try {
      const folder = await api.chooseFolder();
      if (folder !== null) {
        await store.saveSettings({ config_dir: folder });
        // Only a folder that was saved can be said to have no harness.toml.
        if (store.getState().bootstrap?.settings.config_dir === folder) setChosen(folder);
      }
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };

  const retry = async () => {
    setBusy(true);
    setError(null);
    setStill(false);
    try {
      await store.reloadConfig();
      const next = store.getState().bootstrap?.config;
      if (next && sameConfig(next, config)) setStill(true);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };

  const fromEnv = config.state !== 'ready' && config.from_env;
  const chooseButton = fromEnv ? null : (
    <button
      type="button"
      className={config.state === 'missing' ? 'primary-button' : 'secondary-button'}
      disabled={busy}
      onClick={() => void choose()}
    >
      Choose config folder
    </button>
  );
  const retryButton = (
    <button type="button" className={config.state === 'invalid' ? 'primary-button' : 'secondary-button'} disabled={busy} onClick={() => void retry()}>
      Try again
    </button>
  );

  return (
    <SetupLayout>
      <ConfigWords config={config} chosen={chosen} />
      {fromEnv && <p className="setup-small">The folder comes from the LABMATE_CONFIG variable, so it can&apos;t be changed here.</p>}
      {config.state !== 'ready' && (
        <div className="setup-actions">
          {config.state === 'missing' ? (
            <>
              {chooseButton}
              {retryButton}
            </>
          ) : (
            <>
              {retryButton}
              {chooseButton}
            </>
          )}
        </div>
      )}
      {still && <p className="setup-small" role="status">Still the same.</p>}
      {settingsError && (
        <p role="alert" className="header-error">
          {settingsError}
        </p>
      )}
      {error && (
        <p role="alert" className="header-error">
          {error}
        </p>
      )}
    </SetupLayout>
  );
}
