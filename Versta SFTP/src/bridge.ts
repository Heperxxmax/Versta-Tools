// Connects the interface to the Rust backend. It keeps the `window.sftpApi`
// shape the Electron preload had, so components call the same methods.
import { invoke } from '@tauri-apps/api/core';
import { listen, type Event } from '@tauri-apps/api/event';
import type {
  AppSettings,
  FileEntry,
  FileReadResult,
  GeneratedSshKeyResult,
  HostConfig,
  HostGroup,
  MediaPreviewUrl,
  SecurityInfo,
  TransferProgress,
  UpdateState,
} from '../shared/types';
import type { ArchiveFileResult, ArchiveListing } from '../shared/archive';

/** Rejects with an Error, as the Electron bridge did, so callers read `.message`. */
async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (error) {
    throw error instanceof Error ? error : new Error(String(error));
  }
}

function subscribe<T>(event: string, cb: (payload: T) => void): () => void {
  let disposed = false;
  let unlisten: (() => void) | null = null;
  void listen<T>(event, (e: Event<T>) => cb(e.payload)).then((stop) => {
    if (disposed) stop();
    else unlisten = stop;
  });
  return () => {
    disposed = true;
    unlisten?.();
  };
}

const api = {
  setupRequestedOnLaunch: () => call<boolean>('setup_requested_on_launch'),
  dragSetupWindow: () => call<void>('drag_setup_window'),
  resizeSetupWindow: (finishing: boolean, reducedMotion: boolean) =>
    call<void>('resize_setup_window', { finishing, reducedMotion }),
  finishSetupWithoutServer: (preferences: Pick<AppSettings, 'showHidden' | 'computeFolderSizes' | 'confirmDelete'>) =>
    call<void>('finish_setup_without_server', { preferences }),
  hosts: {
    list: () => call<HostConfig[]>('hosts_list'),
    save: (host: HostConfig) => call<HostConfig>('hosts_save', { host }),
    delete: (id: string) => call<void>('hosts_delete', { id }),
  },
  groups: {
    list: () => call<HostGroup[]>('groups_list'),
    save: (group: HostGroup) => call<void>('groups_save', { group }),
    delete: (id: string) => call<void>('groups_delete', { id }),
  },
  theme: {
    get: () => call<string>('theme_get'),
    set: (themeId: string) => call<void>('theme_set', { themeId }),
  },
  settings: {
    get: () => call<AppSettings>('settings_get'),
    set: (patch: Partial<AppSettings>) => call<AppSettings>('settings_set', { patch }),
  },
  updates: {
    getState: () => call<UpdateState>('updates_get_state'),
    check: () => call<UpdateState>('updates_check'),
    install: () => call<void>('updates_install'),
    onState: (cb: (state: UpdateState) => void) => subscribe('updates:state', cb),
  },
  sftp: {
    testConnection: (host: HostConfig) => call<void>('sftp_test_connection', { host }),
    generateSshKey: (host: HostConfig, password: string) =>
      call<GeneratedSshKeyResult | null>('sftp_generate_ssh_key', { host, password }),
    connect: (hostId: string) => call<{ sessionId: string; security?: SecurityInfo }>('sftp_connect', { hostId }),
    connectAndSave: (host: HostConfig, preferences: Pick<AppSettings, 'showHidden' | 'computeFolderSizes' | 'confirmDelete'>) => call<{
      sessionId: string;
      security?: SecurityInfo;
      host: HostConfig;
      entries: FileEntry[];
    }>('sftp_connect_and_save', { host, preferences }),
    disconnect: (sessionId: string) => call<void>('sftp_disconnect', { sessionId }),
    list: (sessionId: string, remotePath: string) => call<FileEntry[]>('sftp_list', { sessionId, remotePath }),
    mkdir: (sessionId: string, remotePath: string) => call<void>('sftp_mkdir', { sessionId, remotePath }),
    delete: (sessionId: string, entry: FileEntry) => call<void>('sftp_delete', { sessionId, entry }),
    rename: (sessionId: string, fromPath: string, toPath: string) =>
      call<void>('sftp_rename', { sessionId, fromPath, toPath }),
    upload: (sessionId: string, localPath: string, remotePath: string, fileName: string) =>
      call<void>('sftp_upload', { sessionId, localPath, remotePath, fileName }),
    download: (sessionId: string, remotePath: string, localPath: string, fileName: string) =>
      call<void>('sftp_download', { sessionId, remotePath, localPath, fileName }),
    copyRemoteFile: (
      sourceSessionId: string,
      sourceRemotePath: string,
      destSessionId: string,
      destRemotePath: string,
      fileName: string,
    ) => call<void>('sftp_copy_remote_file', { sourceSessionId, sourceRemotePath, destSessionId, destRemotePath, fileName }),
    uploadEntry: (sessionId: string, localPath: string, remotePath: string, fileName: string) =>
      call<void>('sftp_upload_entry', { sessionId, localPath, remotePath, fileName }),
    downloadEntry: (sessionId: string, remotePath: string, localPath: string, fileName: string, isDirectory: boolean) =>
      call<void>('sftp_download_entry', { sessionId, remotePath, localPath, fileName, isDirectory }),
    copyRemoteEntry: (
      sourceSessionId: string,
      sourceRemotePath: string,
      destSessionId: string,
      destRemotePath: string,
      fileName: string,
      isDirectory: boolean,
    ) =>
      call<void>('sftp_copy_remote_entry', {
        sourceSessionId,
        sourceRemotePath,
        destSessionId,
        destRemotePath,
        fileName,
        isDirectory,
      }),
    createFile: (sessionId: string, remotePath: string) => call<void>('sftp_create_file', { sessionId, remotePath }),
    readFile: (sessionId: string, remotePath: string) => call<FileReadResult>('sftp_read_file', { sessionId, remotePath }),
    createMediaPreview: (sessionId: string, remotePath: string) =>
      call<MediaPreviewUrl>('sftp_create_media_preview', { sessionId, remotePath }),
    writeFile: (sessionId: string, remotePath: string, content: string) =>
      call<void>('sftp_write_file', { sessionId, remotePath, content }),
    dirSize: (sessionId: string, remotePath: string) => call<number>('sftp_dir_size', { sessionId, remotePath }),
    archiveList: (sessionId: string, archivePath: string) =>
      call<ArchiveListing>('sftp_archive_list', { sessionId, archivePath }),
    archiveExtract: (sessionId: string, archivePath: string) =>
      call<string>('sftp_archive_extract', { sessionId, archivePath }),
    archiveReadFile: (sessionId: string, archivePath: string, internalPath: string) =>
      call<ArchiveFileResult>('sftp_archive_read_file', { sessionId, archivePath, internalPath }),
  },
  local: {
    list: (dirPath: string) => call<FileEntry[]>('local_list', { dirPath }),
    home: () => call<string>('local_home'),
    resolvePath: (targetPath: string) => call<string>('local_resolve_path', { targetPath }),
    drives: () => call<string[]>('local_drives'),
    mkdir: (dirPath: string) => call<void>('local_mkdir', { dirPath }),
    delete: (targetPath: string) => call<void>('local_delete', { targetPath }),
    rename: (fromPath: string, toPath: string) => call<void>('local_rename', { fromPath, toPath }),
    copyFile: (fromPath: string, toPath: string) => call<void>('local_copy_file', { fromPath, toPath }),
    copyEntry: (fromPath: string, toPath: string) => call<void>('local_copy_entry', { fromPath, toPath }),
    createFile: (filePath: string) => call<void>('local_create_file', { filePath }),
    readFile: (filePath: string) => call<FileReadResult>('local_read_file', { filePath }),
    createMediaPreview: (filePath: string) => call<MediaPreviewUrl>('local_create_media_preview', { filePath }),
    writeFile: (filePath: string, content: string) => call<void>('local_write_file', { filePath, content }),
    dirSize: (dirPath: string) => call<number>('local_dir_size', { dirPath }),
    archiveList: (archivePath: string) => call<ArchiveListing>('local_archive_list', { archivePath }),
    archiveExtract: (archivePath: string) => call<string>('local_archive_extract', { archivePath }),
    archiveReadFile: (archivePath: string, internalPath: string) =>
      call<ArchiveFileResult>('local_archive_read_file', { archivePath, internalPath }),
  },
  dialogs: {
    pickPrivateKey: () => call<string | null>('dialog_pick_private_key'),
    pickLocalDir: () => call<string | null>('dialog_pick_local_dir'),
    pickLocalFiles: () => call<FileEntry[]>('dialog_pick_local_files'),
  },
  mediaPreview: {
    release: (url: string) => call<void>('media_preview_release', { url }),
  },
  onTransferProgress: (cb: (progress: TransferProgress) => void) => subscribe('transfer:progress', cb),
};

export type SftpApi = typeof api;

window.sftpApi = api;
