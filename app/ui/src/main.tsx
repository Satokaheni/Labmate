import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import '@fontsource-variable/jetbrains-mono';
import './styles/tokens.css';
import './styles/base.css';
import { App } from './App';
import { guardContextMenu } from './shell/contextMenu';
import { selectApi } from './api/select';

// CSS reads this to put the macOS window effect behind the sidebar.
const isMac = /Mac/.test(navigator.userAgent);
document.documentElement.dataset.platform = isMac ? 'macos' : 'other';

guardContextMenu(document, import.meta.env.DEV);

// The engine is chosen first (inside Tauri it may be a replay), then the view mounts.
void selectApi().then((api) => {
  createRoot(document.getElementById('root')!).render(
    <StrictMode>
      <App api={api} />
    </StrictMode>,
  );
});
