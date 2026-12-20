// The window before anything is set up: no harness config yet (or one that is not usable). Shows what
// was looked for and where, and lets the user choose a config folder. The layout is shared with the
// start-up failure.
import { useState, type ReactNode } from 'react';
import type { ConfigState } from '../bindings/ConfigState';
import { useApi } from '../api/context';
import { useStore } from '../state/context';
import { useSettingsError } from '../state/hooks';
import { errorText } from '../state/helpers';
import { Mark } from './Mark';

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

export function SetupScreen({ config }: { config: ConfigState }) {
  const api = useApi();
  const store = useStore();
  const settingsError = useSettingsError();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const choose = async () => {
    setBusy(true);
    setError(null);
    try {
      const folder = await api.chooseFolder();
      if (folder !== null) await store.saveSettings({ config_dir: folder });
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };

  // Saving the settings again reads the config from disk, so a fixed config is picked up.
  const retry = () => void store.saveSettings({});

  const chooseButton = (
    <button type="button" className="secondary-button" disabled={busy} onClick={() => void choose()}>
      Choose config folder
    </button>
  );

  return (
    <SetupLayout>
      {config.state === 'missing' ? (
        <>
          <h1 className="setup-title">Labmate has no harness config yet</h1>
          <p className="setup-text">
            Labmate looked for it at <code>{config.path}</code> and found none.
          </p>
          <div className="setup-actions">{chooseButton}</div>
        </>
      ) : config.state === 'invalid' ? (
        <>
          <h1 className="setup-title">The harness config isn&apos;t usable</h1>
          <p className="setup-text">{config.message}</p>
          <div className="setup-actions">
            <button type="button" className="primary-button" onClick={retry}>
              Try again
            </button>
            {chooseButton}
          </div>
        </>
      ) : null}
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
