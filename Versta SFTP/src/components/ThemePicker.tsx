import type { CSSProperties } from 'react';
import { Check, Moon, Sun } from 'lucide-react';
import { useTheme } from '../theme/ThemeContext';

interface Props {
  selected: string | null;
  onSelect: (id: string) => void;
  disabled?: boolean;
  simple?: boolean;
}

export function ThemePicker({ selected, onSelect, disabled, simple }: Props) {
  const { availableThemes } = useTheme();
  return (
    <div className="settings-themes" role="group" aria-label="Theme">
      {availableThemes.map(({ id, label, colors }) => (
        <button
          key={id}
          type="button"
          className="settings-theme"
          aria-pressed={selected === id}
          disabled={disabled}
          onClick={() => onSelect(id)}
        >
          {!simple && <span className="settings-theme-preview" aria-hidden="true" style={{
            '--preview-bg': colors.bg,
            '--preview-panel': colors.bgPanel,
            '--preview-border': colors.border,
            '--preview-accent': colors.accent,
          } as CSSProperties}>
            <span className="settings-preview-sidebar"><i /><i /></span>
            <span className="settings-preview-pane"><i /><i /><i /></span>
            <span className="settings-preview-pane"><i /><i /></span>
          </span>}
          <span className="settings-theme-label">
            {simple && <span className="setup-theme-icon">{id === 'black' ? <Moon size={18} /> : <Sun size={18} />}</span>}
            {label}
            {!simple && selected === id && <Check size={15} aria-hidden="true" />}
          </span>
        </button>
      ))}
    </div>
  );
}
