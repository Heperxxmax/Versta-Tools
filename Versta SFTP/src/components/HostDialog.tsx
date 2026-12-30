import { useLayoutEffect, useRef, useState, type CSSProperties, type KeyboardEvent } from 'react';
import { v4 as uuidv4 } from 'uuid';
import { Check, ChevronDown, Copy, Files, KeyRound, LoaderCircle, LockKeyhole, MonitorCog, Server, Settings2, SkipForward, Terminal, X } from 'lucide-react';
import type { AuthMethod, HostConfig } from '../../shared/types';
import { friendlyError, useToast } from './ToastProvider';
import { useTheme } from '../theme/ThemeContext';
import { getTheme, themeVariables } from '../theme/themes';
import { ThemePicker } from './ThemePicker';
import { LogoMark } from './Logo';
import { FilePreferences, type FileSettings } from './FilePreferences';

type Props = {
  onClose: () => void;
} & ({
  initial: HostConfig | null;
  onSave: (host: HostConfig) => Promise<void>;
  setup?: undefined;
} | {
  initial: null;
  onSave: (host: HostConfig, preferences: FileSettings) => Promise<void>;
  setup: {
    phase: 'intro' | 'ready' | 'finishing';
    preferences: FileSettings;
    includeServer: boolean;
    onFinishWithoutServer: (preferences: FileSettings) => Promise<void>;
  };
});

type SetupStep = 'theme' | 'preferences' | 'server';
const SETUP_STEPS: SetupStep[] = ['theme', 'preferences', 'server'];
const initialSetupColors = themeVariables(getTheme('black')) as CSSProperties;

const ACCENT_COLORS = [
  { name: 'Blue', value: '#3b82f6' },
  { name: 'Red', value: '#ef4444' },
  { name: 'Green', value: '#22c55e' },
  { name: 'Amber', value: '#f59e0b' },
  { name: 'Purple', value: '#a855f7' },
  { name: 'Cyan', value: '#06b6d4' },
];

const AUTH_OPTIONS = [
  { value: 'password', label: 'Password', icon: LockKeyhole },
  { value: 'privateKey', label: 'SSH key', icon: KeyRound },
  { value: 'agent', label: 'SSH agent', icon: Terminal },
] as const;

function connectionErrorMessage(error: unknown) {
  const message = error instanceof Error ? error.message : String(error);
  if (/ECONNREFUSED/i.test(message)) return 'The server refused the connection. Check the address and port.';
  if (/ETIMEDOUT|timed out|timeout/i.test(message)) return 'The server did not respond in time. Check the address, port and that the server is up.';
  if (/ENOTFOUND|EAI_AGAIN|getaddrinfo/i.test(message)) return 'Could not find a server at this address. Check the host name.';
  if (/all configured authentication methods failed|authentication failed/i.test(message)) return 'The server rejected the sign-in details. Check the username, password or SSH key.';
  return friendlyError(error) || 'Could not connect to the server.';
}

function parseConnectionAddress(value: string) {
  const input = value.trim();
  if (!input) return null;

  if (/^(sftp|ssh):\/\//i.test(input)) {
    try {
      const url = new URL(input);
      if (!url.hostname) return null;
      return {
        address: url.hostname.replace(/^\[|\]$/g, ''),
        port: url.port || undefined,
        username: url.username ? decodeURIComponent(url.username) : undefined,
      };
    } catch {
      return null;
    }
  }

  const match = input.match(/^(?:([^@/]+)@)?(\[[^\]]+\]|[^:/?#]+):(\d{1,5})$/);
  if (!match) return null;
  const port = Number(match[3]);
  if (port < 1 || port > 65535) return null;
  return {
    address: match[2].replace(/^\[|\]$/g, ''),
    port: String(port),
    username: match[1] || undefined,
  };
}

export function HostDialog({ initial, onClose, onSave, setup }: Props) {
  const toast = useToast();
  const { themeId, setThemeId } = useTheme();
  const dialogRef = useRef<HTMLDivElement>(null);
  const addressRef = useRef<HTMLInputElement>(null);
  const credentialsRef = useRef<HTMLDivElement>(null);
  const previousCredentialsHeight = useRef<number | null>(null);
  const [address, setAddress] = useState(initial?.address ?? '');
  const [port, setPort] = useState(initial?.port?.toString() ?? '22');
  const [username, setUsername] = useState(initial?.username ?? '');
  const [password, setPassword] = useState('');
  const [keyPassword, setKeyPassword] = useState('');
  const [generatingKey, setGeneratingKey] = useState(false);
  const [generatedPublicKey, setGeneratedPublicKey] = useState('');
  const [generatedKeyAccepted, setGeneratedKeyAccepted] = useState(false);
  const [authMethod, setAuthMethod] = useState<AuthMethod | null>(setup ? null : initial?.authMethod ?? 'password');
  const [privateKeyPath, setPrivateKeyPath] = useState(initial?.privateKeyPath ?? '');
  const [passphrase, setPassphrase] = useState('');
  const [agentPath, setAgentPath] = useState(initial?.agentPath ?? '');
  const [showAdvanced, setShowAdvanced] = useState(false);
  const [label, setLabel] = useState(initial?.label ?? '');
  const [remotePath, setRemotePath] = useState(initial?.remotePath ?? '/');
  const [color, setColor] = useState(initial?.color ?? ACCENT_COLORS[0].value);
  const [saving, setSaving] = useState(false);
  const [finishingWithoutServer, setFinishingWithoutServer] = useState(false);
  const [testing, setTesting] = useState(false);
  const [closing, setClosing] = useState(false);
  const [step, setStep] = useState<SetupStep>(setup ? 'theme' : 'server');
  const [preferences, setPreferences] = useState<FileSettings | undefined>(() => setup && ({
    showHidden: setup.preferences.showHidden,
    computeFolderSizes: setup.preferences.computeFolderSizes,
    confirmDelete: setup.preferences.confirmDelete,
  }));
  const [changingTheme, setChangingTheme] = useState(false);
  const [setupTheme, setSetupTheme] = useState<string | null>(null);
  const firstServerFields = useRef<HTMLDivElement>(null);
  const preferencesRef = useRef<HTMLDivElement>(null);
  const setupPhase = setup?.phase;
  const setupBusy = saving || finishingWithoutServer || changingTheme || (setupPhase !== undefined && setupPhase !== 'ready');
  const isClosing = closing || setupPhase === 'finishing';
  const finishAfterPreferences = step === 'preferences' && setup?.includeServer === false;

  useLayoutEffect(() => {
    const opener = document.activeElement;
    return () => {
      if (opener instanceof HTMLElement) opener.focus();
    };
  }, []);

  useLayoutEffect(() => {
    const dialog = dialogRef.current;
    if (dialog) dialog.inert = setupPhase === 'intro' || setupPhase === 'finishing';
    if (setupPhase === 'intro' || setupPhase === 'finishing') return;
    if (step === 'theme') {
      (dialog?.querySelector<HTMLElement>('.settings-theme[aria-pressed="true"]') ?? dialog)?.focus();
    } else if (step === 'preferences') preferencesRef.current?.querySelector('button')?.focus();
    else if (setupPhase === 'ready') dialog?.focus();
    else addressRef.current?.focus();
  }, [step, setupPhase]);

  useLayoutEffect(() => {
    if (firstServerFields.current) firstServerFields.current.inert = setupBusy;
  }, [setupBusy]);

  useLayoutEffect(() => {
    const panel = credentialsRef.current;
    const previousHeight = previousCredentialsHeight.current;
    previousCredentialsHeight.current = null;
    if (!panel || previousHeight === null) return;

    const nextHeight = panel.offsetHeight;
    if (previousHeight === nextHeight) return;

    const animation = panel.animate(
      [{ height: `${previousHeight}px` }, { height: `${nextHeight}px` }],
      { duration: 230, easing: 'cubic-bezier(.2, .75, .25, 1)' },
    );
    return () => animation.cancel();
  }, [authMethod]);

  function changeAuthMethod(method: AuthMethod) {
    if (method !== authMethod) {
      if (!window.matchMedia('(prefers-reduced-motion: reduce)').matches) {
        previousCredentialsHeight.current = credentialsRef.current?.offsetHeight ?? null;
      }
      setAuthMethod(method);
    }
  }

  function requestClose() {
    if (closing) return;
    if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) {
      onClose();
      return;
    }
    setClosing(true);
  }

  function handleKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    event.stopPropagation();
    if (isClosing) {
      event.preventDefault();
      return;
    }
    if (event.key === 'Escape' && !setup) {
      event.preventDefault();
      requestClose();
    }
    if (event.key !== 'Tab') return;

    const controls = Array.from(event.currentTarget.querySelectorAll<HTMLElement>(
      'button:not(:disabled), input:not(:disabled), textarea:not(:disabled)',
    )).filter((control) => !control.closest('[inert]') && control.getClientRects().length > 0);
    const first = controls[0];
    const last = controls[controls.length - 1];
    if (!first || (event.shiftKey ? document.activeElement === first || document.activeElement === event.currentTarget : document.activeElement === last)) {
      event.preventDefault();
      (event.shiftKey ? last : first)?.focus();
    }
  }

  const updateAddress = (value: string) => {
    const parsed = parseConnectionAddress(value);
    if (!parsed) {
      setAddress(value);
      return;
    }
    setAddress(parsed.address);
    if (parsed.port) setPort(parsed.port);
    if (parsed.username) setUsername(parsed.username);
  };

  const portNumber = Number(port);
  const validPort = Number.isInteger(portNumber) && portNumber > 0 && portNumber <= 65535;
  const hasCredential = authMethod === 'password'
    ? Boolean(password.trim() || initial?.hasPassword)
    : authMethod === 'privateKey'
      ? Boolean(privateKeyPath.trim())
      : authMethod === 'agent';
  const canSubmit = Boolean(address.trim() && username.trim() && validPort && hasCredential && !setupBusy && !testing && !generatingKey && !isClosing);

  const makeHost = (authMethod: AuthMethod): HostConfig => {
    const finalLabel = label.trim() || `${username.trim()}@${address.trim()}`;
    return {
      id: initial?.id ?? uuidv4(),
      label: finalLabel,
      address: address.trim(),
      port: portNumber,
      username: username.trim(),
      authMethod,
      password: authMethod === 'password' && password ? password : undefined,
      privateKeyPath: authMethod === 'privateKey' ? privateKeyPath.trim() : undefined,
      passphrase: authMethod === 'privateKey' && passphrase ? passphrase : undefined,
      agentPath: authMethod === 'agent' && agentPath.trim() ? agentPath.trim() : undefined,
      remotePath: remotePath.trim() || '/',
      color,
      createdAt: initial?.createdAt ?? Date.now(),
    };
  };

  const handleSave = async () => {
    if (!canSubmit || !authMethod) return;
    if (setup) dialogRef.current?.focus();
    setSaving(true);
    try {
      const host = makeHost(authMethod);
      if (setup) {
        if (preferences) await onSave(host, preferences);
      } else {
        await onSave(host);
        requestClose();
      }
    } catch (error) {
      if (setup) toast.error(connectionErrorMessage(error));
      else toast.error(error);
    } finally {
      setSaving(false);
    }
  };

  const selectSetupTheme = async (id: string) => {
    if (id === setupTheme || setupBusy) return;
    if (id === themeId) {
      setSetupTheme(id);
      return;
    }
    setChangingTheme(true);
    try {
      await setThemeId(id);
      setSetupTheme(id);
    } catch (error) {
      toast.error(error);
    } finally {
      setChangingTheme(false);
    }
  };

  const finishWithoutServer = async () => {
    if (!setup || !preferences || setupBusy || generatingKey) return;
    dialogRef.current?.focus();
    setFinishingWithoutServer(true);
    try {
      await setup.onFinishWithoutServer(preferences);
    } catch (error) {
      toast.error(error);
    } finally {
      setFinishingWithoutServer(false);
    }
  };

  const testConnection = async () => {
    if (!canSubmit || !authMethod) return;
    setTesting(true);
    try {
      await window.sftpApi.sftp.testConnection(makeHost(authMethod));
      toast.success('Connection successful.');
    } catch (error) {
      toast.error(connectionErrorMessage(error));
    } finally {
      setTesting(false);
    }
  };

  const pickKey = async () => {
    try {
      const selectedPath = await window.sftpApi.dialogs.pickPrivateKey();
      if (selectedPath) setPrivateKeyPath(selectedPath);
    } catch (error) {
      toast.error(error);
    }
  };

  const generateSshKey = async () => {
    if (!address.trim() || !username.trim() || !validPort || !keyPassword.trim() || generatingKey) return;
    setGeneratingKey(true);
    setGeneratedPublicKey('');
    setGeneratedKeyAccepted(false);
    try {
      const host: HostConfig = {
        id: initial?.id ?? uuidv4(),
        label: label.trim() || `${username.trim()}@${address.trim()}`,
        address: address.trim(),
        port: portNumber,
        username: username.trim(),
        authMethod: 'password',
        password: keyPassword,
        remotePath: remotePath.trim() || '/',
        color,
        createdAt: initial?.createdAt ?? Date.now(),
      };
      const result = await window.sftpApi.sftp.generateSshKey(host, keyPassword);
      if (!result) return;
      setPrivateKeyPath(result.privateKeyPath);
      setGeneratedPublicKey(result.publicKey);
      setGeneratedKeyAccepted(result.acceptedByServer);
      setPassphrase('');
      setKeyPassword('');
    } catch (error) {
      toast.error(connectionErrorMessage(error));
    } finally {
      setGeneratingKey(false);
    }
  };

  return (
    <div
      className={setup ? 'modal-overlay setup-overlay' : 'modal-overlay connection-overlay'}
      style={setup && !setupTheme ? initialSetupColors : undefined}
      data-closing={isClosing}
      onMouseDown={(event) => !setup && event.target === event.currentTarget && requestClose()}
      onAnimationEnd={(event) => {
        if (closing && event.target === event.currentTarget && event.animationName === 'connection-overlay-out') onClose();
      }}
    >
      <div
        ref={dialogRef}
        className={`modal settings-window connection-dialog${setup ? ' setup-dialog' : ''}`}
        role="dialog"
        aria-modal="true"
        aria-labelledby="host-dialog-title"
        tabIndex={setup ? -1 : undefined}
        onKeyDown={handleKeyDown}
      >
        <header
          className="settings-header"
          onPointerDown={setupPhase === 'ready' ? (event) => {
            if (event.isPrimary && event.button === 0) {
              void window.sftpApi.dragSetupWindow().catch(toast.error);
            }
          } : undefined}
        >
          <span className="settings-header-icon" aria-hidden="true">{step === 'theme' ? <MonitorCog size={20} /> : step === 'preferences' ? <Files size={20} /> : <Server size={20} />}</span>
          <div className={setup ? 'setup-heading' : undefined}>
            {setup && <span className="setup-step-label">Step {SETUP_STEPS.indexOf(step) + 1} of {setup.includeServer ? SETUP_STEPS.length : SETUP_STEPS.length - 1}</span>}
            <h2 id="host-dialog-title">{step === 'theme' ? 'Choose your theme' : step === 'preferences' ? 'File preferences' : setup ? 'Connect to a server' : initial ? 'Connection settings' : 'Add server'}</h2>
          </div>
          {setup && (
            <div className="setup-brand" aria-hidden="true">
              <LogoMark size={24} />
              <span>VerstaSFTP</span>
            </div>
          )}
          {!setup && <button type="button" className="icon-btn settings-close" onClick={requestClose} aria-label="Close connection settings"><X size={18} /></button>}
        </header>

        {setup && step === 'theme' && (
          <div className="settings-scroll setup-theme setup-step-content">
            <ThemePicker selected={setupTheme} onSelect={(id) => void selectSetupTheme(id)} disabled={setupBusy} simple />
          </div>
        )}
        {setup && step === 'preferences' && preferences && (
          <div className="settings-scroll setup-step-content" ref={preferencesRef}>
            <FilePreferences settings={preferences} onChange={(patch) => setPreferences({ ...preferences, ...patch })} />
          </div>
        )}
        {setup?.includeServer !== false && <div hidden={step !== 'server'} ref={setup ? firstServerFields : undefined} className={`settings-scroll connection-scroll${setup && step === 'server' ? ' setup-step-content' : ''}`}>
          <section className="settings-section" aria-labelledby="host-server-heading">
            <h3 id="host-server-heading"><Server size={16} aria-hidden="true" /> Server details</h3>
            <div className="settings-group">
              <div className="host-form-grid connection-fields">
                <label className="host-field">
                  <span>Address</span>
                  <input ref={addressRef} value={address} onChange={(e) => setAddress(e.target.value)} onPaste={(e) => { const pasted = e.clipboardData.getData('text'); if (parseConnectionAddress(pasted)) { e.preventDefault(); updateAddress(pasted); } }} onBlur={(e) => updateAddress(e.target.value)} placeholder="server.example.com" />
                </label>
                <label className="host-field">
                  <span>Port</span>
                  <input type="number" min="1" max="65535" value={port} aria-invalid={Boolean(port && !validPort)} aria-describedby={port && !validPort ? 'host-port-error' : undefined} onChange={(e) => setPort(e.target.value)} />
                </label>
                {port && !validPort && <div id="host-port-error" className="host-field-error host-field-wide">Enter a port from 1 to 65535.</div>}
                <label className="host-field host-field-wide"><span>Username</span><input value={username} onChange={(e) => setUsername(e.target.value)} placeholder="user" /></label>
              </div>
            </div>
          </section>

          <section className="settings-section" aria-labelledby="host-auth-heading">
            <h3 id="host-auth-heading"><LockKeyhole size={16} aria-hidden="true" /> Authentication</h3>
            <div className="settings-group">
              <div className="connection-methods" role="group" aria-label="Sign-in method">
                {AUTH_OPTIONS.map(({ value, label: methodLabel, icon: Icon }) => (
                  <button type="button" key={value} className="connection-method" aria-pressed={authMethod === value} onClick={() => changeAuthMethod(value)}>
                    <Icon size={16} aria-hidden="true" />
                    {methodLabel}
                    {authMethod === value && <Check size={13} className="connection-method-check" aria-hidden="true" />}
                  </button>
                ))}
              </div>
              <div ref={credentialsRef} className="connection-credentials">
                {authMethod && <div key={authMethod} className="connection-fields connection-credential-content">
                  {authMethod === 'password' && (
                    <label className="host-field">
                      <span><LockKeyhole size={13} />Password</span>
                      <input type="password" value={password} onChange={(e) => setPassword(e.target.value)} placeholder={initial?.hasPassword ? 'Leave empty to keep the current one' : 'Enter the password'} autoComplete="new-password" />
                    </label>
                  )}

                  {authMethod === 'privateKey' && (
                    <>
                      <div className="host-key-generate-card">
                        <div className="host-key-generate-title"><KeyRound size={15} /><strong>Create an SSH key</strong></div>
                        <p>Enter your SFTP password. The app checks the connection, adds the public key to the server and tests signing in with the new key.</p>
                        <label className="host-field">
                          <span><LockKeyhole size={13} />SFTP password</span>
                          <input type="password" value={keyPassword} onChange={(e) => setKeyPassword(e.target.value)} placeholder="Enter the server password" autoComplete="new-password" disabled={generatingKey} />
                        </label>
                        <button className="btn secondary" type="button" onClick={generateSshKey} disabled={!keyPassword.trim() || !address.trim() || !username.trim() || !validPort || generatingKey}>
                          {generatingKey ? <><LoaderCircle size={14} className="connection-check-spinner" />Checking access and creating the key…</> : 'Generate SSH key'}
                        </button>
                      </div>
                      {generatedPublicKey && <div className={`host-key-generated-note${generatedKeyAccepted ? '' : ' is-warning'}`} role="status">
                        <div className="host-key-result-title">{generatedKeyAccepted ? <Check size={14} /> : <KeyRound size={14} />}{generatedKeyAccepted ? 'Key created and tested. The server accepts it.' : 'Key created. The server has not confirmed signing in with it yet.'}</div>
                        <p>This is the public key. Copy it and add it to the SSH key settings of your server if it was not installed automatically. The app keeps the private key to connect.</p>
                        <textarea className="host-public-key" value={generatedPublicKey} readOnly rows={3} aria-label="Public SSH key" onFocus={(event) => event.currentTarget.select()} />
                        <button className="btn secondary host-key-copy" type="button" onClick={async () => {
                          try { await navigator.clipboard.writeText(generatedPublicKey); toast.success('Public SSH key copied'); }
                          catch { toast.error('Could not copy the key. Select the text and copy it manually.'); }
                        }}><Copy size={14} />Copy key</button>
                      </div>}
                      <label className="host-field">
                        <span><KeyRound size={13} />Or choose an existing key</span>
                        <div className="host-key-picker">
                          <input value={generatedPublicKey ? 'Key created by VerstaSFTP' : privateKeyPath} readOnly placeholder="Choose an OpenSSH, PEM or PPK file" title={privateKeyPath} />
                          <button className="btn secondary" type="button" onClick={pickKey}>Choose file</button>
                        </div>
                        <small className="host-key-hint">OpenSSH, PEM and PuTTY PPK are supported; for a protected key, enter its passphrase below.</small>
                      </label>
                      {!generatedPublicKey && <label className="host-field">
                        <span>Key passphrase <small>(if the key is protected)</small></span>
                        <input type="password" value={passphrase} onChange={(e) => setPassphrase(e.target.value)} placeholder={initial?.hasPassphrase ? 'Leave empty to keep the current one' : 'Optional'} autoComplete="new-password" />
                      </label>}
                    </>
                  )}

                  {authMethod === 'agent' && (
                    <>
                      <div className="host-auth-hint">Uses keys already added to your SSH agent. On Windows, start the “OpenSSH Authentication Agent” service and add a key with <code>ssh-add</code>.</div>
                      <label className="host-field">
                        <span>Agent path <small>(optional)</small></span>
                        <input value={agentPath} onChange={(e) => setAgentPath(e.target.value)} placeholder="Default: the system SSH agent" />
                      </label>
                    </>
                  )}
                </div>}
              </div>
            </div>
          </section>

          <div className="settings-group">
            <button type="button" className="setting-row connection-advanced-toggle" aria-expanded={showAdvanced} aria-controls="host-advanced" onClick={() => setShowAdvanced((value) => !value)}>
              <span><Settings2 size={16} aria-hidden="true" /> Advanced options</span>
              <ChevronDown size={16} aria-hidden="true" />
            </button>
            <div className="connection-advanced" id="host-advanced" aria-hidden={!showAdvanced}>
              <div className="connection-advanced-clip">
                <fieldset className="connection-fields" disabled={!showAdvanced}>
                  <div className="host-form-grid">
                    <label className="host-field host-field-wide"><span>Connection name</span><input value={label} onChange={(e) => setLabel(e.target.value)} placeholder={username && address ? `${username}@${address}` : 'My server'} /></label>
                    <label className="host-field host-field-wide"><span>Starting folder on the server</span><input value={remotePath} onChange={(e) => setRemotePath(e.target.value)} placeholder="/" /></label>
                  </div>
                  <div className="host-color-picker" role="group" aria-label="Server color">
                    <span>Server color</span>
                    {ACCENT_COLORS.map(({ name, value }) => (
                      <button key={value} type="button" aria-label={name} title={name} aria-pressed={color === value} onClick={() => setColor(value)} style={{ backgroundColor: value }} />
                    ))}
                  </div>
                </fieldset>
              </div>
            </div>
          </div>
        </div>}

        {setup && (
          <>
            {saving && <div className="remote-connection-progress" role="progressbar" aria-label="Connecting to server" />}
            <footer className="settings-footer setup-footer">
              {step === 'server' && (
                <button type="button" className="btn secondary setup-skip" disabled={setupBusy || generatingKey} onClick={() => void finishWithoutServer()}>
                  <SkipForward size={16} aria-hidden="true" />
                  <span>Skip server setup</span>
                </button>
              )}
              {step !== 'theme' && <button type="button" className="btn secondary" disabled={setupBusy || generatingKey} onClick={() => setStep(step === 'server' ? 'preferences' : 'theme')}>Back</button>}
              {step === 'server'
                ? <button type="button" className="btn" disabled={!canSubmit} onClick={handleSave}>{saving ? 'Connecting…' : 'Connect and finish'}</button>
                : finishAfterPreferences
                  ? <button type="button" className="btn" disabled={setupBusy} onClick={() => void finishWithoutServer()}>{finishingWithoutServer ? 'Saving…' : 'Finish setup'}</button>
                  : <button type="button" className="btn" disabled={setupBusy || (step === 'theme' && !setupTheme)} onClick={() => setStep(step === 'theme' ? 'preferences' : 'server')}>Next</button>}
            </footer>
          </>
        )}
        {!setup && (
          <footer className="settings-footer connection-footer">
            <button type="button" className="btn secondary connection-test" disabled={!canSubmit} onClick={testConnection}>
              {testing && <LoaderCircle size={14} className="connection-check-spinner" aria-hidden="true" />}
              {testing ? 'Testing…' : 'Test connection'}
            </button>
            <button type="button" className="btn secondary" onClick={requestClose}>Cancel</button>
            <button type="button" className="btn" disabled={!canSubmit} onClick={handleSave}>{saving ? 'Saving…' : initial ? 'Save changes' : 'Save server'}</button>
          </footer>
        )}
      </div>
    </div>
  );
}
