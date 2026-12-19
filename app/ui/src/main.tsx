import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import '@fontsource-variable/jetbrains-mono';
import './styles/tokens.css';
import './styles/base.css';
import { App } from './App';

// CSS reads this to put the macOS window effect behind the sidebar.
const isMac = /Mac/.test(navigator.userAgent);
document.documentElement.dataset.platform = isMac ? 'macos' : 'other';

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
