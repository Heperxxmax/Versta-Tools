export type AuthMethod = 'password' | 'privateKey' | 'agent';

export interface GeneratedSshKeyResult {
  privateKeyPath: string;
  publicKey: string;
  installedOnServer: boolean;
  acceptedByServer: boolean;
}

export interface HostConfig {
  id: string;
  label: string;
  address: string;
  port: number;
  username: string;
  authMethod: AuthMethod;
  password?: string; // encrypted at rest, decrypted only in main process
  privateKeyPath?: string;
  /** Optional SSH agent socket or named pipe path; defaults to the system agent. */
  agentPath?: string;
  passphrase?: string; // encrypted at rest
  remotePath?: string;
  hasPassword?: boolean;
  hasPassphrase?: boolean;
  groupId?: string | null;
  color?: string;
  createdAt: number;
  lastConnectedAt?: number;
}

export interface HostGroup {
  id: string;
  label: string;
}

export interface FileEntry {
  name: string;
  path: string;
  isDirectory: boolean;
  isSymlink: boolean;
  size: number;
  modifiedAt: number;
  permissions?: string;
}

export type TransferDirection = 'upload' | 'download';

export interface TransferProgress {
  id: string;
  direction: TransferDirection;
  fileName: string;
  sourcePath: string;
  destPath: string;
  bytesTransferred: number;
  totalBytes: number;
  /** Files fully transferred within this entry (a folder walk discovers many). */
  filesTransferred?: number;
  /** Files discovered so far within this entry (grows as a folder is walked). */
  totalFiles?: number;
  done: boolean;
  error?: string;
}

export type UpdateStatus =
  | 'idle'
  | 'checking'
  | 'available'
  | 'downloading'
  | 'downloaded'
  | 'up-to-date'
  | 'unsupported'
  | 'managed'
  | 'error';

export interface UpdateState {
  status: UpdateStatus;
  currentVersion: string;
  version?: string;
  percent?: number;
  error?: string;
}

export interface ThemeDefinition {
  id: string;
  label: string;
  isDark: boolean;
  colors: {
    bg: string;
    bgElevated: string;
    bgPanel: string;
    bgInput: string;
    border: string;
    borderStrong: string;
    text: string;
    textMuted: string;
    accent: string;
    accentSecondary: string;
    accentText: string;
    accentHover: string;
    hover: string;
    selection: string;
    selectionRemote: string;
    danger: string;
    success: string;
    warning: string;
  };
}

export interface AppSettings {
  themeId: string;
  setupCompleted: boolean;
  firstTransferSeen: boolean;
  /** Show dot-files / dot-folders in both panes. */
  showHidden: boolean;
  /** Ask before deleting files. */
  confirmDelete: boolean;
  /** Recursively compute directory sizes (costly on large remote trees). */
  computeFolderSizes: boolean;
  /** Automatically check for updates on startup and every six hours. */
  autoCheckUpdates: boolean;
}

export const DEFAULT_SETTINGS: AppSettings = {
  themeId: 'black',
  setupCompleted: false,
  firstTransferSeen: false,
  showHidden: true,
  confirmDelete: true,
  computeFolderSizes: false,
  autoCheckUpdates: true,
};

export interface SecurityInfo {
  kex: string;
  cipher: string;
  hostKeyType: string;
}

export interface FileReadResult {
  kind: 'image' | 'video' | 'text' | 'binary' | 'too-large';
  size: number;
  mimeType?: string;
  dataUrl?: string;
  textContent?: string;
}

export interface MediaPreviewUrl {
  url: string;
  mimeType: string;
  size: number;
}
