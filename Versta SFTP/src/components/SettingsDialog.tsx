import { useLayoutEffect, useRef, type KeyboardEvent } from 'react';
import { Download, Files, MonitorCog, RefreshCw, Settings2, X } from 'lucide-react';
import type { AppSettings, UpdateState } from '../../shared/types';
import { useTheme } from '../theme/ThemeContext';
import { friendlyError, useToast } from './ToastProvider';
import { ThemePicker } from './ThemePicker';
import { FilePreferences, SettingToggle } from './FilePreferences';

interface Props {
  settings: AppSettings;
  updateState: UpdateState;
  onChange: (patch: Partial<AppSettings>) => void;
  onCheckUpdates: () => void;
  onInstallUpdate: () => void;
  onClose: () => void;
}

function updateMessage(state: UpdateState): string {
  switch (state.status) {
    case 'idle': return '';
    case 'checking': return 'Checking for updates…';
    case 'available': return `Version ${state.version} is available.`;
    case 'downloading': return `Downloading the update… ${state.percent ?? 0}%`;
    case 'downloaded': return 'Ready to install.';
    case 'up-to-date': return 'You have the latest version.';
    case 'unsupported': return 'Updates are unavailable in this build.';
    case 'managed': return 'Versta App updates Terminal and SFTP together.';
    case 'error': return friendlyError(state.error || 'Could not check for updates. Try again later.');
  }
}

export function SettingsDialog({ settings, updateState, onChange, onCheckUpdates, onInstallUpdate, onClose }: Props) {
  const toast = useToast();
  const { themeId, setThemeId } = useTheme();
  const dialogRef = useRef<HTMLDivElement>(null);
  const closeRef = useRef<HTMLButtonElement>(null);

  useLayoutEffect(() => {
    const opener = document.activeElement;
    closeRef.current?.focus();
    return () => {
      if (opener instanceof HTMLElement) opener.focus();
    };
  }, []);

  function handleKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    event.stopPropagation();
    if (event.key === 'Escape') {
      event.preventDefault();
      onClose();
    }
    if (event.key !== 'Tab') return;

    const buttons = dialogRef.current?.querySelectorAll<HTMLButtonElement>('button');
    if (!buttons?.length) return;
    const first = buttons[0];
    const last = buttons[buttons.length - 1];
    if (event.shiftKey ? document.activeElement === first : document.activeElement === last) {
      event.preventDefault();
      (event.shiftKey ? last : first).focus();
    }
  }

  const { status, currentVersion } = updateState;
  const readyToInstall = status === 'downloaded';
  const canCheck = status === 'idle' || status === 'up-to-date' || status === 'error';
  const message = updateMessage(updateState);

  return (
    <div className="modal-overlay" onMouseDown={(event) => event.target === event.currentTarget && onClose()}>
      <div className="modal settings-window" ref={dialogRef} role="dialog" aria-modal="true" aria-labelledby="settings-title" onKeyDown={handleKeyDown}>
        <header className="settings-header">
          <span className="settings-header-icon" aria-hidden="true"><Settings2 size={20} /></span>
          <h2 id="settings-title">Settings</h2>
          <button type="button" ref={closeRef} className="icon-btn settings-close" onClick={onClose} aria-label="Close settings">
            <X size={18} />
          </button>
        </header>

        <div className="settings-scroll">
          <section className="settings-section" aria-labelledby="settings-appearance">
            <h3 id="settings-appearance"><MonitorCog size={16} aria-hidden="true" /> Appearance</h3>
            <ThemePicker selected={themeId} onSelect={(id) => { if (id !== themeId) void setThemeId(id).catch(toast.error); }} />
          </section>

          <section className="settings-section" aria-labelledby="settings-files">
            <h3 id="settings-files"><Files size={16} aria-hidden="true" /> Files</h3>
            <FilePreferences settings={settings} onChange={onChange} />
          </section>

          <section className="settings-section" aria-labelledby="settings-updates">
            <h3 id="settings-updates"><Download size={16} aria-hidden="true" /> Updates</h3>
            <div className="settings-group">
              <div className="settings-update">
                <div className="setting-text">
                  <span className="setting-label">VerstaSFTP {currentVersion && <span className="settings-version">v{currentVersion}</span>}</span>
                  <span className="setting-hint" role="status">{message}</span>
                </div>
                {status !== 'managed' && <button
                  type="button"
                  className="btn secondary settings-update-action"
                  aria-disabled={!readyToInstall && !canCheck}
                  onClick={readyToInstall ? onInstallUpdate : canCheck ? onCheckUpdates : undefined}
                >
                  <RefreshCw size={14} className={status === 'checking' ? 'settings-spinning' : undefined} aria-hidden="true" />
                  {readyToInstall ? 'Restart and update' : 'Check for updates'}
                </button>}
                {status === 'downloading' && (
                  <progress className="settings-progress" value={updateState.percent} max={100} aria-label="Update download" />
                )}
              </div>
              {status !== 'managed' && <SettingToggle label="Check for updates automatically" checked={settings.autoCheckUpdates} onToggle={(value) => onChange({ autoCheckUpdates: value })} />}
            </div>
          </section>
        </div>

        <footer className="settings-footer">Changes are saved automatically</footer>
      </div>
    </div>
  );
}
