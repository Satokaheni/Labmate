export type Theme = 'system' | 'light' | 'dark';

// 'system' removes the attribute, so the CSS follows prefers-color-scheme.
export function applyTheme(theme: Theme): void {
  const root = document.documentElement;
  if (theme === 'system') {
    root.removeAttribute('data-theme');
  } else {
    root.setAttribute('data-theme', theme);
  }
}
