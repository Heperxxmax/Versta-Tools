import { useState } from 'react';
import { QUICK_FILE_EXTENSIONS } from '../../shared/fileKind';
import { IconX } from './icons';

interface Props {
  onClose: () => void;
  onCreate: (fileName: string) => void;
}

export function NewFileDialog({ onClose, onCreate }: Props) {
  const [name, setName] = useState('');
  const [createEnvFile, setCreateEnvFile] = useState(false);

  const applyExt = (ext: string) => {
    if (ext === 'env') {
      setCreateEnvFile(true);
      setName('.env');
      return;
    }
    setCreateEnvFile(false);
    setName((prev) => {
      const base = (createEnvFile ? '' : prev).trim() || 'untitled';
      const dot = base.lastIndexOf('.');
      const stem = dot > 0 ? base.slice(0, dot) : base;
      return `${stem}.${ext}`;
    });
  };

  const isValid = createEnvFile || (name.trim().length > 0 && !/[\\/:*?"<>|]/.test(name));

  const handleCreate = () => {
    if (!isValid) return;
    onCreate(createEnvFile ? '.env' : name.trim());
  };

  return (
    <div className="modal-overlay" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="modal new-file-dialog">
        <div className="winscp-titlebar">
          <span>New file</span>
          <button className="icon-btn" onClick={onClose}>
            <IconX />
          </button>
        </div>

        <div className="form-row">
          <label>File name</label>
          {createEnvFile ? (
            <div className="new-file-env-name" aria-live="polite">
              <span className="new-file-env-dot" aria-hidden="true" />
              <span>.env</span>
              <span className="new-file-env-hint">named by its extension</span>
            </div>
          ) : (
            <input
              autoFocus
              value={name}
              onChange={(e) => {
                const value = e.target.value;
                const isEnvName = value.trim() === '.env';
                setCreateEnvFile(isEnvName);
                setName(isEnvName ? '.env' : value);
              }}
              placeholder="for example, index.html"
              onKeyDown={(e) => e.key === 'Enter' && handleCreate()}
            />
          )}
        </div>

        <div className="form-row">
          <label>Quick extension</label>
          <div className="ext-chip-row">
            {QUICK_FILE_EXTENSIONS.map((ext) => (
              <button key={ext} className={`ext-chip${createEnvFile && ext === 'env' ? ' is-selected' : ''}`} aria-pressed={createEnvFile && ext === 'env'} onClick={() => applyExt(ext)}>
                .{ext}
              </button>
            ))}
          </div>
        </div>

        <div className="modal-actions">
          <button className="btn secondary" onClick={onClose}>
            Cancel
          </button>
          <button className="btn" disabled={!isValid} onClick={handleCreate}>
            Create
          </button>
        </div>
      </div>
    </div>
  );
}
