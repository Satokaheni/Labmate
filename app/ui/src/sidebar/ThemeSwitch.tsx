// The theme control at the sidebar's foot: System, Light, Dark, as a radio group.
import { Monitor, Moon, Sun } from 'lucide-react';
import { useStore } from '../state/context';
import { useBootstrap } from '../state/hooks';
import { applyTheme, type Theme } from '../shell/theme';

const OPTIONS: Array<{ value: Theme; label: string; Icon: typeof Monitor }> = [
  { value: 'system', label: 'System', Icon: Monitor },
  { value: 'light', label: 'Light', Icon: Sun },
  { value: 'dark', label: 'Dark', Icon: Moon },
];

export function ThemeSwitch() {
  const store = useStore();
  const saved = useBootstrap()?.settings.theme;
  const current: Theme = OPTIONS.some((o) => o.value === saved) ? (saved as Theme) : 'system';

  const choose = (theme: Theme) => {
    applyTheme(theme);
    void store.saveSettings({ theme });
  };

  return (
    <div role="radiogroup" aria-label="Theme" className="theme-switch">
      {OPTIONS.map(({ value, label, Icon }, i) => {
        const checked = value === current;
        return (
          <button
            key={value}
            type="button"
            role="radio"
            aria-checked={checked}
            aria-label={label}
            title={label}
            tabIndex={checked ? 0 : -1}
            onClick={() => choose(value)}
            onKeyDown={(e) => {
              const step = e.key === 'ArrowRight' || e.key === 'ArrowDown' ? 1 : e.key === 'ArrowLeft' || e.key === 'ArrowUp' ? -1 : 0;
              if (step === 0) return;
              e.preventDefault();
              const next = OPTIONS[(i + step + OPTIONS.length) % OPTIONS.length];
              choose(next.value);
              (e.currentTarget.parentElement?.querySelector(`[aria-label="${next.label}"]`) as HTMLElement | null)?.focus();
            }}
          >
            <Icon size={14} aria-hidden="true" />
          </button>
        );
      })}
    </div>
  );
}
