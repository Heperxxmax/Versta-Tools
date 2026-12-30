import { useId } from 'react';
import type { AppSettings } from '../../shared/types';

export type FileSettings = Pick<AppSettings, 'showHidden' | 'computeFolderSizes' | 'confirmDelete'>;

export function SettingToggle({ label, hint, checked, onToggle }: {
  label: string;
  hint?: string;
  checked: boolean;
  onToggle: (value: boolean) => void;
}) {
  const id = useId();
  return (
    <button
      type="button"
      className="setting-row"
      role="switch"
      aria-checked={checked}
      aria-labelledby={id}
      aria-describedby={hint ? `${id}-hint` : undefined}
      onClick={() => onToggle(!checked)}
    >
      <span className="setting-text">
        <span id={id} className="setting-label">{label}</span>
        {hint && <span id={`${id}-hint`} className="setting-hint">{hint}</span>}
      </span>
      <span className="setting-switch" aria-hidden="true" />
    </button>
  );
}

export function FilePreferences({ settings, onChange }: {
  settings: FileSettings;
  onChange: (patch: Partial<FileSettings>) => void;
}) {
  return (
    <div className="settings-group">
      <SettingToggle label="Show hidden files" checked={settings.showHidden} onToggle={(value) => onChange({ showHidden: value })} />
      <SettingToggle label="Show local folder sizes" hint="Large folders can take longer to load." checked={settings.computeFolderSizes} onToggle={(value) => onChange({ computeFolderSizes: value })} />
      <SettingToggle label="Confirm deletion" checked={settings.confirmDelete} onToggle={(value) => onChange({ confirmDelete: value })} />
    </div>
  );
}
