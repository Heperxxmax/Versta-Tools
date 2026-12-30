export function formatSize(bytes: number, isDir: boolean): string {
  if (isDir) return '—';
  if (bytes < 1024) return `${bytes} B`;
  const units = ['KB', 'MB', 'GB', 'TB'];
  let value = bytes / 1024;
  let unitIndex = 0;
  while (value >= 1024 && unitIndex < units.length - 1) {
    value /= 1024;
    unitIndex += 1;
  }
  return `${value.toFixed(value < 10 ? 1 : 0)} ${units[unitIndex]}`;
}

export function formatSpeed(bytesPerSec: number): string {
  if (!bytesPerSec || bytesPerSec < 1024) return `${Math.round(bytesPerSec || 0)} B/s`;
  const units = ['KB/s', 'MB/s', 'GB/s'];
  let value = bytesPerSec / 1024;
  let unitIndex = 0;
  while (value >= 1024 && unitIndex < units.length - 1) {
    value /= 1024;
    unitIndex += 1;
  }
  return `${value.toFixed(value < 10 ? 1 : 0)} ${units[unitIndex]}`;
}

const dateFormatter = new Intl.DateTimeFormat(undefined, {
  month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit',
});
const dateWithYearFormatter = new Intl.DateTimeFormat(undefined, {
  month: 'short', day: 'numeric', year: 'numeric', hour: '2-digit', minute: '2-digit',
});

export function formatDate(epochSeconds: number): string {
  if (!epochSeconds) return '';
  const date = new Date(epochSeconds * 1000);
  return (date.getFullYear() === new Date().getFullYear() ? dateFormatter : dateWithYearFormatter).format(date);
}

export function posixJoin(base: string, name: string): string {
  if (base === '/' || base === '') return `/${name}`;
  return base.endsWith('/') ? `${base}${name}` : `${base}/${name}`;
}

export function posixDirname(p: string): string {
  if (p === '/' || !p.includes('/')) return '/';
  const trimmed = p.replace(/\/+$/, '');
  const idx = trimmed.lastIndexOf('/');
  return idx <= 0 ? '/' : trimmed.slice(0, idx);
}

/**
 * Parent directory for a Windows-style local path. Keeps drive roots intact:
 * "C:\\Users\\ivan" -> "C:\\Users", "C:\\Users" -> "C:\\", "C:\\" -> "C:\\".
 */
export function localDirname(p: string): string {
  const trimmed = p.replace(/[\\/]+$/, '');
  const idx = Math.max(trimmed.lastIndexOf('\\'), trimmed.lastIndexOf('/'));
  if (idx < 0) return p;
  const parent = trimmed.slice(0, idx);
  // A bare drive letter ("C:") must become the drive root ("C:\\").
  return /^[A-Za-z]:$/.test(parent) ? `${parent}\\` : parent || p;
}
