export interface ArchiveEntry {
  path: string;
  size: number;
  isDirectory: boolean;
}

export interface ArchiveListing {
  entries: ArchiveEntry[];
  totalSize: number;
  format: string;
}

export interface ArchiveFileResult {
  kind: 'text' | 'image' | 'binary' | 'too-large';
  size: number;
  textContent?: string;
  dataUrl?: string;
  mimeType?: string;
}

export function isArchiveName(name: string): boolean {
  return /\.(zip|tar|tgz|gz)$/i.test(name);
}
