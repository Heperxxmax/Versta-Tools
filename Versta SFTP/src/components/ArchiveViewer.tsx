import { useEffect, useMemo, useState } from 'react';
import { Archive, ArrowLeft, ChevronRight, Download, File, LoaderCircle, Search } from 'lucide-react';
import type { FileEntry } from '../../shared/types';
import type { ArchiveEntry, ArchiveFileResult, ArchiveListing } from '../../shared/archive';
import { formatSize } from '../utils/format';
import { friendlyError, useToast } from './ToastProvider';
import { IconFolder } from './icons';
import { ViewerHeader } from './ViewerHeader';

interface Props {
  side: 'local' | 'remote';
  entry: FileEntry;
  sessionId: string | null;
  onClose: () => void;
  onExtracted?: (path: string) => void;
}

export function ArchiveViewer({ side, entry, sessionId, onClose, onExtracted }: Props) {
  const toast = useToast();
  const [listing, setListing] = useState<ArchiveListing | null>(null);
  const [error, setError] = useState('');
  const [query, setQuery] = useState('');
  const [extracting, setExtracting] = useState(false);
  const [notice, setNotice] = useState('');
  const [folderPath, setFolderPath] = useState('');
  const [filePreview, setFilePreview] = useState<{ path: string; result?: ArchiveFileResult; error?: string } | null>(null);

  useEffect(() => {
    let cancelled = false;
    setListing(null);
    setError('');
    setFolderPath('');
    setQuery('');
    setFilePreview(null);
    const request = side === 'local'
      ? window.sftpApi.local.archiveList(entry.path)
      : window.sftpApi.sftp.archiveList(sessionId ?? '', entry.path);
    request.then((result) => { if (!cancelled) setListing(result); })
      .catch((cause) => { if (!cancelled) { setError(friendlyError(cause)); toast.error(cause); } });
    return () => { cancelled = true; };
  }, [side, entry.path, sessionId]);

  const visible = useMemo<ArchiveEntry[]>(() => {
    const needle = query.trim().toLocaleLowerCase();
    const entries = listing?.entries ?? [];
    if (needle) return entries.filter((item) => item.path.toLocaleLowerCase().includes(needle)).slice(0, 1000);
    const prefix = folderPath ? `${folderPath}/` : '';
    const children = new Map<string, ArchiveEntry>();
    for (const item of entries) {
      const normalized = item.path.replace(/\\/g, '/').replace(/\/$/, '');
      if (folderPath && !normalized.startsWith(prefix)) continue;
      const remaining = folderPath ? normalized.slice(prefix.length) : normalized;
      if (!remaining) continue;
      const slash = remaining.indexOf('/');
      if (slash >= 0) {
        const name = remaining.slice(0, slash);
        const fullPath = `${prefix}${name}`;
        children.set(fullPath, { path: fullPath, size: 0, isDirectory: true });
      } else {
        children.set(normalized, { ...item, path: normalized });
      }
    }
    return [...children.values()].sort((a, b) => {
      if (a.isDirectory !== b.isDirectory) return a.isDirectory ? -1 : 1;
      return a.path.split('/').pop()!.localeCompare(b.path.split('/').pop()!);
    }).slice(0, 1000);
  }, [listing, query, folderPath]);

  const openFile = async (item: ArchiveEntry) => {
    setFilePreview({ path: item.path });
    try {
      const result = side === 'local'
        ? await window.sftpApi.local.archiveReadFile(entry.path, item.path)
        : await window.sftpApi.sftp.archiveReadFile(sessionId ?? '', entry.path, item.path);
      setFilePreview({ path: item.path, result });
    } catch (cause) {
      setFilePreview({ path: item.path, error: friendlyError(cause) });
      toast.error(cause);
    }
  };

  const folderParts = folderPath ? folderPath.split('/') : [];
  const enterFolder = (path: string) => { setFolderPath(path); setQuery(''); setFilePreview(null); };

  const extract = async () => {
    if (extracting) return;
    setExtracting(true);
    setError('');
    setNotice('');
    try {
      const destination = side === 'local'
        ? await window.sftpApi.local.archiveExtract(entry.path)
        : await window.sftpApi.sftp.archiveExtract(sessionId ?? '', entry.path);
      setNotice(`Archive extracted: ${destination}`);
      onExtracted?.(destination);
      toast.success('Archive extracted.');
    } catch (cause) {
      setError(friendlyError(cause));
      toast.error(cause);
    } finally {
      setExtracting(false);
    }
  };

  return (
    <div className="modal-overlay" onMouseDown={(event) => event.target === event.currentTarget && onClose()}>
      <section className="modal viewer-modal archive-modal" role="dialog" aria-modal="true" aria-label={`Archive: ${entry.name}`}>
        <ViewerHeader
          name={entry.name}
          path={entry.path}
          icon={<Archive size={19} />}
          onClose={onClose}
          actions={
            <button type="button" className="btn viewer-action" onClick={extract} disabled={extracting || !listing}>
              {extracting ? <LoaderCircle size={15} className="connection-check-spinner" /> : <Download size={15} />}
              {extracting ? 'Extracting…' : 'Extract here'}
            </button>
          }
        />
        <div className="archive-toolbar">
          <label className="archive-search"><Search size={15} aria-hidden="true" /><input type="search" value={query} onChange={(event) => setQuery(event.target.value)} placeholder="Search archive…" aria-label="Search archive" /></label>
          {listing && <span>{listing.format} · {listing.entries.length.toLocaleString()} items · {formatSize(listing.totalSize, false)} unpacked</span>}
        </div>
        {listing && (
          <nav className="archive-breadcrumb" aria-label="Path inside the archive">
            {folderPath && <button className="archive-back" onClick={() => enterFolder(folderParts.slice(0, -1).join('/'))} title="Back"><ArrowLeft size={15} /></button>}
            <button className={folderParts.length ? '' : 'is-current'} onClick={() => enterFolder('')}>{entry.name}</button>
            {folderParts.map((part, index) => (
              <span className="archive-crumb-part" key={`${part}-${index}`}><ChevronRight size={13} /><button className={index === folderParts.length - 1 ? 'is-current' : ''} onClick={() => enterFolder(folderParts.slice(0, index + 1).join('/'))}>{part}</button></span>
            ))}
          </nav>
        )}
        <div className="archive-list" aria-live="polite">
          {error && <div className="viewer-error" role="alert">{error}</div>}
          {!error && !listing && <div className="viewer-status"><LoaderCircle size={18} className="connection-check-spinner" />Reading the archive contents…</div>}
          {filePreview && (
            <section className="archive-file-preview" aria-label={`File ${filePreview.path}`}>
              <header><button className="archive-file-back" onClick={() => setFilePreview(null)}><ArrowLeft size={15} /> Back to archive contents</button><span title={filePreview.path}>{filePreview.path}</span></header>
              {!filePreview.result && !filePreview.error && <div className="viewer-status"><LoaderCircle size={18} className="connection-check-spinner" />Opening the file…</div>}
              {filePreview.error && <div className="viewer-error" role="alert">{filePreview.error}</div>}
              {filePreview.result?.kind === 'text' && <pre className="archive-file-text">{filePreview.result.textContent}</pre>}
              {filePreview.result?.kind === 'image' && <div className="archive-file-image-wrap"><img src={filePreview.result.dataUrl} alt={filePreview.path} /></div>}
              {filePreview.result?.kind === 'binary' && <div className="viewer-status">Preview is not available for this file type.</div>}
              {filePreview.result?.kind === 'too-large' && <div className="viewer-status">This file is too large to preview ({formatSize(filePreview.result.size, false)}). Extract the archive to open it.</div>}
            </section>
          )}
          {!filePreview && listing && visible.length === 0 && <div className="viewer-status">Nothing found in this folder.</div>}
          {!filePreview && visible.map((item) => (
            <button className="archive-row" key={item.path} title={item.path} onClick={() => item.isDirectory ? enterFolder(item.path) : void openFile(item)}>
              {item.isDirectory ? <IconFolder /> : <File size={15} aria-hidden="true" />}
              <span className="archive-path">{item.path.split('/').pop()}</span>
              <span className="archive-size">{item.isDirectory ? 'Folder' : formatSize(item.size, false)}</span>
            </button>
          ))}
          {!filePreview && listing && visible.length >= 1000 && <div className="archive-list-note">Showing the first 1000 items. Use search to find the rest.</div>}
        </div>
        <footer className="viewer-statusbar archive-statusbar">
          {error ? <span className="archive-error-summary">Could not process the archive</span> : notice || (side === 'remote' ? listing?.format === 'ZIP' ? 'The ZIP contents are read directly from the server; a file is downloaded when you open it.' : 'The archive is downloaded temporarily; extracting sends the files to this server folder.' : 'The archive is processed on this computer.')}
        </footer>
      </section>
    </div>
  );
}
