import { describe, expect, it } from 'vitest';
import { formatSize, formatSpeed, formatDate, posixJoin, posixDirname, localDirname } from './format';

describe('formatSize', () => {
  it('marks directories with a dash', () => {
    expect(formatSize(4096, true)).toBe('—');
  });

  it('shows bytes below 1 KB', () => {
    expect(formatSize(0, false)).toBe('0 B');
    expect(formatSize(512, false)).toBe('512 B');
    expect(formatSize(1023, false)).toBe('1023 B');
  });

  it('scales up through units', () => {
    expect(formatSize(1024, false)).toBe('1.0 KB');
    expect(formatSize(1024 * 1024, false)).toBe('1.0 MB');
    expect(formatSize(5 * 1024 * 1024 * 1024, false)).toBe('5.0 GB');
  });

  it('drops the decimal for values >= 10', () => {
    expect(formatSize(15 * 1024, false)).toBe('15 KB');
  });
});

describe('formatSpeed', () => {
  it('handles zero and falsy input without NaN', () => {
    expect(formatSpeed(0)).toBe('0 B/s');
    expect(formatSpeed(Number.NaN)).toBe('0 B/s');
  });

  it('formats KB/s and MB/s', () => {
    expect(formatSpeed(2048)).toBe('2.0 KB/s');
    expect(formatSpeed(3 * 1024 * 1024)).toBe('3.0 MB/s');
  });
});

describe('formatDate', () => {
  it('returns empty string for falsy timestamps', () => {
    expect(formatDate(0)).toBe('');
  });

  it('treats the argument as epoch SECONDS (not ms)', () => {
    // 2021-01-01T00:00:00Z in seconds.
    const seconds = Date.UTC(2021, 0, 1) / 1000;
    expect(formatDate(seconds)).toContain('2021');
  });
});

describe('posixJoin / posixDirname', () => {
  it('joins onto root and nested paths', () => {
    expect(posixJoin('/', 'a')).toBe('/a');
    expect(posixJoin('', 'a')).toBe('/a');
    expect(posixJoin('/var', 'log')).toBe('/var/log');
    expect(posixJoin('/var/', 'log')).toBe('/var/log');
  });

  it('walks up posix paths and stops at root', () => {
    expect(posixDirname('/var/log')).toBe('/var');
    expect(posixDirname('/var')).toBe('/');
    expect(posixDirname('/')).toBe('/');
  });
});

describe('localDirname (Windows-aware)', () => {
  it('walks up a normal path', () => {
    expect(localDirname('C:\\Users\\ivan')).toBe('C:\\Users');
  });

  it('turns a bare drive into the drive root instead of "C:"', () => {
    expect(localDirname('C:\\Users')).toBe('C:\\');
  });

  it('keeps the drive root stable', () => {
    expect(localDirname('C:\\')).toBe('C:\\');
    expect(localDirname('D:\\')).toBe('D:\\');
  });
});
