// The window. Before the store has started, or while the harness config is missing, the window is the
// start-up or setup screen; once set up it is the sidebar and the centre column.
import { useEffect, useState, type ReactNode } from 'react';
import { ErrorBoundary } from './shell/ErrorBoundary';
import type { Api } from './api/types';
import { ApiProvider } from './api/context';
import { StoreProvider, useStore } from './state/context';
import { useBootstrap, useStartError } from './state/hooks';
import { Shell } from './shell/Shell';
import { SetupLayout, SetupScreen } from './shell/SetupScreen';
import { applyTheme, type Theme } from './shell/theme';
import './styles/sidebar.css';
import './styles/shell.css';
import './styles/header.css';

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
  // Once the window has been set up, a config that later goes wrong keeps the window: the box says so.
  const [setUp, setSetUp] = useState(false);
  const ready = boot?.config.state === 'ready';
  if (ready && !setUp) setSetUp(true);

  useEffect(() => {
    if (saved !== undefined) applyTheme(THEMES.find((t) => t === saved) ?? 'system');
  }, [saved]);

  if (error !== null) return <StartNotice />;
  // Until the engine answers, the window is blank: nothing is claimed about chats or folders yet.
  if (boot === null) return <div className="setup" aria-busy="true"><div className="setup-titlebar" data-tauri-drag-region /></div>;
  if (!ready && !setUp) return <SetupScreen config={boot.config} />;
  return <Shell />;
}

/** The last boundary: whatever nothing else caught. Runs go on in the engine, so the way out is to reload the view. */
export function RootBoundary({ children }: { children: ReactNode }) {
  return (
    <ErrorBoundary
      resetKey="root"
      fallback={(error) => (
        <div className="setup-body" role="alert">
          <p className="setup-text">Labmate's window hit a problem it could not recover from.</p>
          <p className="setup-small">{error.message}</p>
          <div className="setup-actions">
            <button type="button" className="primary-button" onClick={() => window.location.reload()}>
              Reload
            </button>
          </div>
        </div>
      )}
    >
      {children}
    </ErrorBoundary>
  );
}

export function App({ api }: { api: Api }) {
  return (
    <RootBoundary>
      <ApiProvider api={api}>
        <StoreProvider>
          <Window />
        </StoreProvider>
      </ApiProvider>
    </RootBoundary>
  );
}
