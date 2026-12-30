import { useDeferredValue, useEffect, useMemo, useState } from 'react';
import CodeMirror from '@uiw/react-codemirror';
import type { Extension } from '@codemirror/state';
import { javascript } from '@codemirror/lang-javascript';
import { json } from '@codemirror/lang-json';
import { html } from '@codemirror/lang-html';
import { css } from '@codemirror/lang-css';
import { python } from '@codemirror/lang-python';
import { markdown } from '@codemirror/lang-markdown';
import { xml } from '@codemirror/lang-xml';
import { yaml } from '@codemirror/lang-yaml';
import { sql } from '@codemirror/lang-sql';
import { defaultHighlightStyle, StreamLanguage, syntaxHighlighting } from '@codemirror/language';
import { EditorView } from '@codemirror/view';
import { shell } from '@codemirror/legacy-modes/mode/shell';
import { oneDark } from '@codemirror/theme-one-dark';
import { FileText, LoaderCircle, Pencil, Save } from 'lucide-react';
import type { FileEntry, FileReadResult } from '../../shared/types';
import { formatSize } from '../utils/format';
import { useTheme } from '../theme/ThemeContext';
import { ConfirmDialog } from './ConfirmDialog';
import { friendlyError, useToast } from './ToastProvider';
import { ViewerHeader } from './ViewerHeader';

interface Props {
  side: 'local' | 'remote';
  entry: FileEntry;
  sessionId: string | null;
  onClose: () => void;
  onExtracted?: (path: string) => void;
}

function readableError(error: unknown) {
  return friendlyError(error);
}

function languageForFile(fileName: string): Extension[] {
  const extension = fileName.toLowerCase().split('.').pop() ?? '';
  if (['js', 'mjs', 'cjs', 'jsx', 'ts', 'mts', 'cts', 'tsx'].includes(extension)) {
    return [javascript({
      jsx: extension === 'jsx' || extension === 'tsx',
      typescript: ['ts', 'mts', 'cts', 'tsx'].includes(extension),
    })];
  }
  if (['json', 'jsonc', 'json5'].includes(extension)) return [json()];
  if (['html', 'htm'].includes(extension)) return [html()];
  if (['css', 'scss', 'less'].includes(extension)) return [css()];
  if (['py', 'pyw'].includes(extension)) return [python()];
  if (['md', 'markdown', 'mdx'].includes(extension)) return [markdown()];
  if (['xml', 'svg', 'xhtml'].includes(extension)) return [xml()];
  if (['yaml', 'yml'].includes(extension)) return [yaml()];
  if (['sql'].includes(extension)) return [sql()];
  if (['sh', 'bash', 'zsh', 'fish'].includes(extension) || ['dockerfile', 'makefile'].includes(fileName.toLowerCase())) {
    return [StreamLanguage.define(shell)];
  }
  return [];
}

const softLightEditorTheme = [
  EditorView.theme({
    '&': { color: 'var(--color-text)', backgroundColor: 'var(--color-bg-panel)' },
    '.cm-content': { caretColor: 'var(--color-accent)' },
    '.cm-cursor, .cm-dropCursor': { borderLeftColor: 'var(--color-accent)' },
    '.cm-gutters': {
      color: 'var(--color-text-muted)',
      backgroundColor: 'var(--color-bg-panel)',
      borderRightColor: 'var(--color-border)',
    },
    '.cm-activeLine': { backgroundColor: 'color-mix(in srgb, var(--color-accent) 8%, transparent)' },
    '.cm-activeLineGutter': { backgroundColor: 'color-mix(in srgb, var(--color-accent) 10%, var(--color-bg-panel))' },
    '&.cm-focused .cm-selectionBackground, .cm-selectionBackground': {
      backgroundColor: 'var(--color-selection)',
    },
  }),
  syntaxHighlighting(defaultHighlightStyle),
];

export function TextFileViewer({ side, entry, sessionId, onClose }: Props) {
  const { theme } = useTheme();
  const toast = useToast();
  const [result, setResult] = useState<FileReadResult | null>(null);
  const [draft, setDraft] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [editing, setEditing] = useState(false);
  const [saving, setSaving] = useState(false);
  // What to do once the user agrees to drop unsaved edits.
  const [discardAction, setDiscardAction] = useState<'close' | 'stop-editing' | null>(null);
  const hasUnsavedChanges = result?.kind === 'text' && draft !== (result.textContent ?? '');
  const deferredDraft = useDeferredValue(draft);
  const lineCount = useMemo(() => {
    let count = 1;
    for (let index = 0; index < deferredDraft.length; index += 1) {
      const code = deferredDraft.charCodeAt(index);
      if (code === 10 || (code === 13 && deferredDraft.charCodeAt(index + 1) !== 10)) count += 1;
    }
    return count;
  }, [deferredDraft]);
  const editorExtensions = useMemo(
    () => [...languageForFile(entry.name), ...(theme.isDark ? [oneDark] : softLightEditorTheme)],
    [entry.name, theme.isDark],
  );

  useEffect(() => {
    let cancelled = false;
    setResult(null);
    setDraft('');
    setError(null);
    setEditing(false);

    if (entry.isDirectory) {
      setError('This is a folder, not a file. Open it by double-clicking it in the list.');
      return () => { cancelled = true; };
    }

    const load = side === 'local'
      ? window.sftpApi.local.readFile(entry.path)
      : window.sftpApi.sftp.readFile(sessionId ?? '', entry.path);
    load
      .then((res) => {
        if (cancelled) return;
        setResult(res);
        if (res.kind === 'text') setDraft(res.textContent ?? '');
      })
      .catch((err) => {
        if (!cancelled) {
          setError(readableError(err));
          toast.error(err);
        }
      });
    return () => { cancelled = true; };
  }, [side, entry.path, entry.isDirectory, sessionId]);

  const close = () => {
    if (editing && hasUnsavedChanges) setDiscardAction('close');
    else onClose();
  };

  const stopEditing = () => {
    setDraft(result?.kind === 'text' ? result.textContent ?? '' : '');
    setError(null);
    setEditing(false);
  };

  const cancelEditing = () => {
    if (hasUnsavedChanges) setDiscardAction('stop-editing');
    else stopEditing();
  };

  const decideDiscard = (confirmed: boolean) => {
    const action = discardAction;
    setDiscardAction(null);
    if (!confirmed) return;
    if (action === 'close') onClose();
    else stopEditing();
  };

  const save = async () => {
    if (result?.kind !== 'text' || saving) return;
    setSaving(true);
    setError(null);
    try {
      if (side === 'local') {
        await window.sftpApi.local.writeFile(entry.path, draft);
      } else if (sessionId) {
        await window.sftpApi.sftp.writeFile(sessionId, entry.path, draft);
      } else {
        throw new Error('No active connection to the server.');
      }
      setResult({ kind: 'text', size: new TextEncoder().encode(draft).length, textContent: draft });
      setEditing(false);
      toast.success('File saved.');
    } catch (err) {
      setError(readableError(err));
      toast.error(err);
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="modal-overlay" onMouseDown={(e) => e.target === e.currentTarget && close()}>
      <div className="modal viewer-modal text-viewer-modal" role="dialog" aria-modal="true" aria-label={`${editing ? 'Editing' : 'Preview'}: ${entry.name}`}>
        <ViewerHeader
          name={entry.name}
          path={entry.path}
          icon={<FileText size={19} />}
          onClose={close}
          actions={<>
            {result?.kind === 'text' && result.size <= 5 * 1024 * 1024 && !editing && (
              <button type="button" className="btn viewer-action" onClick={() => { setError(null); setEditing(true); }} title="Edit file">
                <Pencil size={14} />Edit
              </button>
            )}
            {editing && (
              <>
                <button type="button" className="btn secondary viewer-action" onClick={cancelEditing} title="Stop editing">
                  Cancel
                </button>
                <button type="button" className="btn viewer-action" onClick={save} disabled={saving || (result?.kind === 'text' && !hasUnsavedChanges)} title="Save file">
                  {saving ? <LoaderCircle size={14} className="connection-check-spinner" /> : <Save size={14} />}
                  {saving ? 'Saving…' : 'Save'}
                </button>
              </>
            )}
          </>}
        />
        <div className="viewer-body">
          {error && <div className="viewer-error" role="alert">{error}</div>}
          {!error && !result && <div className="viewer-status"><LoaderCircle size={18} className="connection-check-spinner" />Loading the preview…</div>}
          {!error && result?.kind === 'too-large' && (
            <div className="viewer-status">This file is too large to preview ({formatSize(result.size, false)}). The limit is 25 MB.</div>
          )}
          {!error && result?.kind === 'binary' && (
            <div className="viewer-status">Preview is not available for this file type.</div>
          )}
          {!error && result?.kind === 'image' && (
            <div className="viewer-image-wrap"><img src={result.dataUrl} alt={entry.name} className="viewer-image" /></div>
          )}
          {result?.kind === 'text' && (
            <div className={`viewer-code-editor${editing ? ' is-editing' : ' is-preview'}`} aria-label={`${editing ? 'Editing' : 'Previewing'} ${entry.name}`}>
              <CodeMirror
                value={editing ? draft : result.textContent ?? ''}
                onChange={editing ? setDraft : undefined}
                extensions={editorExtensions}
                theme="none"
                height="100%"
                editable={editing}
                readOnly={!editing}
                autoFocus={editing}
                indentWithTab
              />
            </div>
          )}
        </div>
        {result?.kind === 'text' && (
          <div className="viewer-statusbar">
            <span className={`viewer-save-state${hasUnsavedChanges ? ' dirty' : ''}`} role="status">
              <span className="viewer-state-dot" aria-hidden="true" />
              {editing ? (hasUnsavedChanges ? 'Unsaved changes' : 'Editing') : 'Read-only'}
            </span>
            <span className="viewer-details">
              <span>UTF-8</span>
              <span>{lineCount.toLocaleString()} {lineCount === 1 ? 'line' : 'lines'}</span>
              <span>{deferredDraft.length.toLocaleString()} chars</span>
            </span>
          </div>
        )}
      </div>
      {discardAction && (
        <ConfirmDialog
          title="Discard changes?"
          text={`Unsaved edits to “${entry.name}” will be lost.`}
          actionLabel="Discard"
          cancelLabel="Keep editing"
          onDecide={decideDiscard}
        />
      )}
    </div>
  );
}
