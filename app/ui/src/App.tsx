// The window. Before the store has started, or while the harness config is missing, the window is the
// start-up or setup screen; once set up it is the sidebar and the centre column.
import { useEffect } from 'react';
import type { Api } from './api/types';
import { ApiProvider } from './api/context';
import { StoreProvider, useStore } from './state/context';
import { useBootstrap, useStartError } from './state/hooks';
import { Shell } from './shell/Shell';
import { SetupLayout, SetupScreen } from './shell/SetupScreen';
import { applyTheme, type Theme } from './shell/theme';
import './styles/sidebar.css';
import './styles/shell.css';

const THEMES: Theme[] = ['system', 'light', 'dark'];

/** Says why the store could not start, with a way to try again. */
export function StartNotice() {
  const store = useStore();
  const error = useStartError();
  if (error === null) return null;
  return (
    <SetupLayout>
      <div role="alert" className="start-notice">
        <p className="setup-text">Labmate could not start: {error}</p>
        <div className="setup-actions">
          <button type="button" className="primary-button" onClick={() => void store.start()}>
            Try again
          </button>
        </div>
      </div>
    </SetupLayout>
  );
}

function Window() {
  const error = useStartError();
  const boot = useBootstrap();
  const saved = boot?.settings.theme;

  useEffect(() => {
    if (saved !== undefined) applyTheme(THEMES.find((t) => t === saved) ?? 'system');
  }, [saved]);

  if (error !== null) return <StartNotice />;
  if (boot && boot.config.state !== 'ready') return <SetupScreen config={boot.config} />;
  return <Shell />;
}

export function App({ api }: { api: Api }) {
  return (
    <ApiProvider api={api}>
      <StoreProvider>
        <Window />
      </StoreProvider>
    </ApiProvider>
  );
}
